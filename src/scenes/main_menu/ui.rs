use crate::ext::ui_layers::{self, click, ClickUi, GameUi};
use pankarta_software::prelude::Scene;
use std::sync::Mutex;

use serde::Deserialize;

use super::controller_viz;
use super::rebind_modal;
use crate::game_settings::{
    GameSettings, HeadTrackingSource, ShadowQuality, BUFFET_SHAKE_MAX, COCKPIT_VIEW_PITCH_MAX, GAME_SETTINGS, HEAD_G_REACTION_MAX,
    SHADOW_DISTANCE_LABELS, SHADOW_MAP_LABELS, SHADOW_NEAR_LABELS, SHADOW_RESOLUTION_LABELS, SHADOW_SMOOTHING_LABELS,
};
use crate::prefabs::ocean::WaterQuality;
use crate::head_tracking;
use crate::selected_level::{SelectedLevel, SELECTED_LEVEL};
use crate::ui::{
    button, label, main_fade_gradient, set_slider, set_toggle_switch, slider, slider_fraction_at,
    toggle_switch, with_left_accent,
};
use pankarta_software::core::app::App;
use pankarta_software::common::color::Color;
use pankarta_software::ui::fill::Fill;
use pankarta_software::ui::ui_node::UiNode;
use pankarta_software::ui::ui_transform::{
    Anchor, BorderEdges, Orientation, PositionValue, SizeValue,
};

const SETTINGS_TABS: [&str; 4] = ["Video", "Controller", "Audio", "Head Tracking"];
const CONNECTED_COLOR: Color = Color::Rgb(80, 220, 120);
const DISCONNECTED_COLOR: Color = Color::Rgb(160, 160, 160);
const METHOD_TEXT: Color = Color::Rgb(155, 155, 155);
/// Same border the video and head-tracking rows use while hovered. A selected
/// controller row keeps it after the cursor leaves.
const SELECTED_ROW: Color = Color::Rgba(255, 255, 255, 160);
/// The row + button's full width and height, and how fast it grows (per second).
const ADD_WIDTH: f32 = 30.0;
const ADD_HEIGHT: f32 = 30.0;
const ADD_EASE: f32 = 18.0;
const CHIP_TEXT: Color = Color::Rgb(220, 220, 220);

/// The controller row chosen for Add input / Clear input. None until a row is clicked.
static SELECTED_CONTROLLER: Mutex<Option<String>> = Mutex::new(None);

#[cfg(windows)]
const HEAD_SOURCES: [HeadTrackingSource; 2] =
    [HeadTrackingSource::TrackIr, HeadTrackingSource::OpenTrack];
#[cfg(not(windows))]
const HEAD_SOURCES: [HeadTrackingSource; 1] = [HeadTrackingSource::OpenTrack];
const SETTINGS_BACKDROP: Color = Color::Rgba(0, 0, 0, 250);
const SETTINGS_BLUR: f32 = 64.0;

pub(crate) fn backdrop() -> UiNode {
    UiNode::container()
        .set_size(SizeValue::Percent(100.0), SizeValue::Percent(100.0))
        .set_position(PositionValue::Start(0.0), PositionValue::Start(0.0))
        .set_background_color(main_fade_gradient())
        .set_transition(400.0)
}

fn show_panel(ui: &mut impl GameUi, app: &mut App, id: &str) {
    for panel_id in ["Main Menu", "Settings", "Play Select"] {
        if let Some(panel) = ui.ui_node(panel_id) {
            panel.set_active(panel_id == id);
        }
    }
    if let Some(backdrop) = ui.ui_node("Backdrop") {
        // Same flat dark backdrop for Play Select as Settings - same reasoning
        // (SETTINGS_BACKDROP's own doc comment): both have enough of their own
        // sidebar+content layout that a flat backdrop reads better than the
        // main menu's left-to-transparent gradient repeating behind it.
        let dark_panel = id == "Settings" || id == "Play Select";
        let color = if dark_panel {
            Fill::Solid(SETTINGS_BACKDROP)
        } else {
            main_fade_gradient()
        };
        let blur = if dark_panel { SETTINGS_BLUR } else { 0.0 };
        backdrop.update_style(|s| s.set_background_color(color).set_background_blur(blur));
    }
}

/// Shows one section to the right of the name list. The list, and its Back
/// button at the bottom, stay where they are.
fn open_settings_section(ui: &mut impl GameUi, app: &mut App, id: &str) {
    if let Some(content) = ui.ui_node("Settings/Content") {
        content.set_active(true);
    }
    for tab_id in SETTINGS_TABS {
        if let Some(tab) = ui.ui_node(&format!("Settings/Content/{tab_id}")) {
            tab.set_active(tab_id == id);
        }
        if let Some(button) = ui.ui_node(&format!("Settings/List/{tab_id}")) {
            let selected = tab_id == id;
            let border = if selected {
                Color::WHITE
            } else {
                Color::TRANSPARENT
            };
            let text = if selected {
                Color::WHITE
            } else {
                Color::Rgb(200, 200, 200)
            };
            button.update_style(|style| style.set_border_color(border).set_text_color(text));
        }
    }
}

/// A `with_left_accent` button sized for a sidebar row - `button()`'s own
/// default padding, same height as the main menu's own top-level Play/
/// Settings/Quit buttons (see `build`), not overridden to something taller.
pub(crate) fn sidebar_button(
    app: &mut App,
    text: &str,
    on_click: impl FnMut(&mut ClickUi, &mut App) + 'static,
) -> UiNode {
    with_left_accent(button(text, on_click).set_size(SizeValue::Grow, SizeValue::Fit))
}

/// An invisible spacer that claims *all* the leftover main-axis space in its
/// container (see `SizeValue::Grow`) - used to pin whatever comes after it to
/// the far edge instead of stacking directly under whatever comes before,
/// CSS flexbox's `justify-content: space-between` for two groups. See the
/// sidebar below: Title/tabs stay pinned to the top, "Back" gets pushed all
/// the way down to the bottom instead of floating in the middle of the column.
pub fn grow_spacer() -> UiNode {
    UiNode::container()
        .set_size(SizeValue::Grow, SizeValue::Grow)
        .set_background_color(Color::TRANSPARENT)
}

/// Settings opens on a list of names. Choosing one shows that section to the
/// right; the list and its Back button stay put at the bottom. Back is
/// `on_back` (main menu, or the pause menu - see `play::ui`).
///
/// The section pages stay direct children of "Settings/Content/{tab}", which
/// is what the slider, toggle and controller rows look up. Safe across scenes
/// because only one scene's UI tree is alive at a time.
pub(crate) fn settings_ui(
    app: &mut App,
    on_back: impl FnMut(&mut ClickUi, &mut App) + 'static,
) -> UiNode {
    UiNode::container()
        .set_orientation(Orientation::Horizontal)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Grow, SizeValue::Grow)
        .set_child_anchor(Anchor::Start, Anchor::Start)
        .set_child(
            "List",
            UiNode::container()
                .set_orientation(Orientation::Vertical)
                .set_background_color(Color::TRANSPARENT)
                .set_size(SizeValue::Pixels(240.0), SizeValue::Grow)
                .set_padding([60.0, 60.0, 40.0, 40.0])
                .set_child_anchor(Anchor::Start, Anchor::Start)
                .set_gap(8.0)
                .set_child(
                    "Title",
                    label("Settings")
                        .set_font_size(32.0)
                        .set_text_color(Color::WHITE),
                )
                .set_child(
                    "Controller",
                    sidebar_button(app, "Controller", |ui, app| {
                        open_settings_section(ui, app, "Controller")
                    }),
                )
                .set_child(
                    "Video",
                    sidebar_button(app, "Video", |ui, app| {
                        open_settings_section(ui, app, "Video")
                    }),
                )
                .set_child(
                    "Audio",
                    sidebar_button(app, "Audio", |ui, app| {
                        open_settings_section(ui, app, "Audio")
                    }),
                )
                .set_child(
                    "Head Tracking",
                    sidebar_button(app, "Head Tracking", |ui, app| {
                        open_settings_section(ui, app, "Head Tracking")
                    }),
                )
                .set_child("BackSpacer", grow_spacer())
                .set_child("Back", sidebar_button(app, "Back", on_back)),
        )
        .set_child(
            "Divider",
            UiNode::container()
                .set_size(SizeValue::Pixels(1.0), SizeValue::Grow)
                .set_background_color(Color::Rgba(255, 255, 255, 40)),
        )
        .set_child(
            "Content",
            UiNode::container()
                .set_background_color(Color::TRANSPARENT)
                .set_size(SizeValue::Grow, SizeValue::Grow)
                .set_padding([60.0, 60.0, 30.0, 30.0])
                .set_child_anchor(Anchor::Start, Anchor::Start)
                .set_gap(20.0)
                .set_child(
                    "Controller",
                    UiNode::container()
                        .set_orientation(Orientation::Vertical)
                        .set_background_color(Color::TRANSPARENT)
                        // Grow, not Fit - needs to fill Content's full available
                        // height so List (below) has a real bounded remainder to
                        // scroll within, instead of auto-growing to fit however
                        // tall List's own content ends up being.
                        .set_size(SizeValue::Grow, SizeValue::Grow)
                        .set_gap(20.0)
                        .set_child(
                            "Title",
                            label("Controller")
                                .set_font_size(26.0)
                                .set_text_color(Color::WHITE),
                        )
                        .set_child("Tabs", controller_tabs(&controller_group_names(&controller_sections())))
                        .set_child("Groups", controller_groups(app))
                        .set_child("Actions", controller_action_buttons(app))
                        .active(false),
                )
                .set_child("Video", video_settings(app).active(false))
                .set_child("Audio", audio_settings(app).active(false))
                .set_child("Head Tracking", head_tracking_settings(app).active(false))
                .active(false),
        )
        .active(false)
}

/// Where the Video page's cards are, under "Settings/Content".
const VIDEO_CARDS: &str = "Video/Cards";

/// Where the Audio page's cards are, under "Settings/Content".
const AUDIO_CARDS: &str = "Audio/Cards";

/// The Audio tab: the volumes - the whole game's (master), and the cockpit's
/// own sounds under it (the RWR's tones).
fn audio_settings(app: &mut App) -> UiNode {
    let tab = format!("{AUDIO_CARDS}/Volume");
    let volume = |app: &mut App, key: &str, name: &str, read: fn(&GameSettings) -> f32, write: fn(&mut GameSettings, f32)| {
        settings_slider_row(app, &tab, key, name, SliderRange { min: 0.0, max: 1.0, step: 0.01, format: percent_text }, read, write)
    };
    let master = volume(app, "Master", "Master volume", |settings| settings.master_volume, |settings, value| {
        settings.master_volume = value
    });
    let cockpit = volume(app, "Cockpit", "Cockpit (RWR tones)", |settings| settings.cockpit_volume, |settings, value| {
        settings.cockpit_volume = value
    });
    let card = settings_card("Volume", None).set_child("Master", master).set_child("Cockpit", cockpit);

    UiNode::container()
        .set_orientation(Orientation::Vertical)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Grow, SizeValue::Grow)
        .set_gap(20.0)
        .set_child(
            "Title",
            label("Audio")
                .set_font_size(26.0)
                .set_text_color(Color::WHITE),
        )
        .set_child(
            "Cards",
            UiNode::container()
                .set_orientation(Orientation::Vertical)
                .set_background_color(Color::TRANSPARENT)
                .set_size(SizeValue::Grow, SizeValue::Grow)
                .set_padding([0.0, 0.0, 0.0, 16.0])
                .set_gap(14.0)
                .set_scrollable(true)
                .set_child("Volume", card),
        )
}

/// The Video tab: a scrolling page of cards, like the Controller page's -
/// the camera, the display, then the graphics (shadows, water), whose every
/// setting is a stepped slider from the lightest on performance (left) to
/// the best looking (right).
fn video_settings(app: &mut App) -> UiNode {
    let tab = |card: &str| format!("{VIDEO_CARDS}/{card}");
    let camera = settings_card("Camera", None)
        .set_child(
            "FreeCameraFollowsPlane",
            settings_toggle_row(
                app,
                &tab("Camera"),
                "FreeCameraFollowsPlane",
                "Free camera follows plane",
                |settings| settings.free_camera_follows_plane,
                |settings| settings.free_camera_follows_plane = !settings.free_camera_follows_plane,
            ),
        )
        .set_child(
            "HeadGReaction",
            settings_slider_row(
                app,
                &tab("Camera"),
                "HeadGReaction",
                "Cockpit head G reaction",
                SliderRange {
                    min: 0.0,
                    max: HEAD_G_REACTION_MAX,
                    step: 0.01,
                    format: percent_text,
                },
                |settings| settings.head_g_reaction,
                |settings, value| settings.head_g_reaction = value,
            ),
        )
        .set_child(
            "BuffetShake",
            settings_slider_row(
                app,
                &tab("Camera"),
                "BuffetShake",
                "Cockpit buffet shake",
                SliderRange {
                    min: 0.0,
                    max: BUFFET_SHAKE_MAX,
                    step: 0.01,
                    format: percent_text,
                },
                |settings| settings.buffet_shake,
                |settings, value| settings.buffet_shake = value,
            ),
        )
        .set_child(
            "CockpitViewPitch",
            settings_slider_row(
                app,
                &tab("Camera"),
                "CockpitViewPitch",
                "Cockpit view angle",
                SliderRange {
                    min: -COCKPIT_VIEW_PITCH_MAX,
                    max: COCKPIT_VIEW_PITCH_MAX,
                    step: 0.1,
                    format: degrees_text,
                },
                |settings| settings.cockpit_view_pitch_deg,
                |settings, value| settings.cockpit_view_pitch_deg = value,
            ),
        );

    let display = settings_card("Display", None)
        .set_child(
            "ShowAircraftNames",
            settings_toggle_row(
                app,
                &tab("Display"),
                "ShowAircraftNames",
                "Unit indicator",
                |settings| settings.show_unit_indicator,
                |settings| settings.show_unit_indicator = !settings.show_unit_indicator,
            ),
        )
        .set_child(
            "ShowInfoCard",
            settings_toggle_row(
                app,
                &tab("Display"),
                "ShowInfoCard",
                "Info card (fps, position, flight data)",
                |settings| settings.show_info_card,
                |settings| settings.show_info_card = !settings.show_info_card,
            ),
        )
        .set_child(
            "HudStaysWithJet",
            settings_toggle_row(
                app,
                &tab("Display"),
                "HudStaysWithJet",
                "HUD stays with the jet",
                |settings| settings.hud_stays_with_jet,
                |settings| settings.hud_stays_with_jet = !settings.hud_stays_with_jet,
            ),
        )
        .set_child(
            "Vsync",
            settings_toggle_row(
                app,
                &tab("Display"),
                "Vsync",
                "Vsync",
                |settings| settings.vsync,
                |settings| settings.vsync = !settings.vsync,
            ),
        );

    const GRAPHICS_HINT: &str = "Left: lighter on performance - right: better looking";
    let mut shadows = settings_card("Shadows", Some(GRAPHICS_HINT));
    let mut water = settings_card("Water", Some(GRAPHICS_HINT));
    for row in STEP_ROWS {
        let node = step_slider_row(app, row);
        match row.card {
            "Shadows" => shadows = shadows.set_child(row.key, node),
            _ => water = water.set_child(row.key, node),
        }
    }

    UiNode::container()
        .set_orientation(Orientation::Vertical)
        .set_background_color(Color::TRANSPARENT)
        // Grow, so the cards below have a bounded height to scroll in
        .set_size(SizeValue::Grow, SizeValue::Grow)
        .set_gap(20.0)
        .set_child(
            "Title",
            label("Video")
                .set_font_size(26.0)
                .set_text_color(Color::WHITE),
        )
        .set_child(
            "Cards",
            UiNode::container()
                .set_orientation(Orientation::Vertical)
                .set_background_color(Color::TRANSPARENT)
                .set_size(SizeValue::Grow, SizeValue::Grow)
                // A gutter for the scrollbar, as on the Controller page
                .set_padding([0.0, 0.0, 0.0, 16.0])
                .set_gap(14.0)
                .set_scrollable(true)
                .set_child("Camera", camera)
                .set_child("Display", display)
                .set_child("Shadows", shadows)
                .set_child("Water", water),
        )
}

/// A settings card - the Controller page's look: its title (and a line
/// under it, when there's a `hint`), then whatever rows the caller adds,
/// each a direct child so its path is ".../{card}/{key}".
fn settings_card(title: &str, hint: Option<&str>) -> UiNode {
    let mut card = UiNode::container()
        .set_orientation(Orientation::Vertical)
        .set_background_color(Color::Rgba(255, 255, 255, 8))
        .set_border_width(1.0)
        .set_border_color(Color::Rgba(255, 255, 255, 30))
        .set_corner_radius(12.0)
        .set_padding(18.0)
        .set_size(SizeValue::Grow, SizeValue::Fit)
        .set_child_anchor(Anchor::Start, Anchor::Start)
        .set_gap(2.0)
        .set_child(
            "Title",
            label(title)
                .set_font_size(18.0)
                .set_text_color(Color::WHITE),
        );
    if let Some(hint) = hint {
        card = card.set_child(
            "Hint",
            label(hint)
                .set_font_size(13.0)
                .set_text_color(METHOD_TEXT),
        );
    }
    card
}

/// One graphics setting as a stepped slider: `steps` from the cheapest
/// (left) to the costliest (right), the one picked shown after it. `read`
/// None: none of them - a preset row's "Custom". Every row is in
/// `STEP_ROWS`, so moving one redraws the others (a preset moves every
/// setting under it; a setting turns its preset to Custom).
#[derive(Clone, Copy)]
struct StepRow {
    /// The card it's on - "Shadows" or "Water".
    card: &'static str,
    key: &'static str,
    name: &'static str,
    steps: &'static [&'static str],
    read: fn(&GameSettings) -> Option<usize>,
    write: fn(&mut GameSettings, usize),
}

impl StepRow {
    fn path(&self) -> String {
        format!("Settings/Content/{VIDEO_CARDS}/{}/{}", self.card, self.key)
    }

    fn fraction(&self, index: usize) -> f32 {
        index as f32 / (self.steps.len() - 1).max(1) as f32
    }

    fn text(&self, index: Option<usize>) -> &'static str {
        index.and_then(|index| self.steps.get(index).copied()).unwrap_or("Custom")
    }
}

const OFF_ON: [&str; 2] = ["Off", "On"];
const WATER_PRESETS: [&str; 4] = ["Low", "Medium", "High", "Ultra"];
const RIPPLE_STEPS: [&str; 3] = ["Flat", "1 layer", "2 layers"];
const TILING_STEPS: [&str; 2] = ["Plain", "Seamless"];

/// Video's graphics settings, in the order their cards show them.
const STEP_ROWS: [StepRow; 14] = [
    StepRow {
        card: "Shadows",
        key: "Quality",
        name: "Shadow quality",
        steps: &ShadowQuality::LABELS,
        read: |settings| settings.shadows.quality().map(|quality| quality as usize),
        write: |settings, index| settings.shadows = ShadowQuality::ALL[index].settings(),
    },
    StepRow {
        card: "Shadows",
        key: "Resolution",
        name: "Resolution",
        steps: &SHADOW_RESOLUTION_LABELS,
        read: |settings| Some(settings.shadows.resolution),
        // Any shadow setting moved turns them on: it's them the player wants to see
        write: |settings, index| {
            settings.shadows.resolution = index;
            settings.shadows.enabled = true;
        },
    },
    StepRow {
        card: "Shadows",
        key: "Distance",
        name: "Distance",
        steps: &SHADOW_DISTANCE_LABELS,
        read: |settings| Some(settings.shadows.distance),
        write: |settings, index| {
            settings.shadows.distance = index;
            settings.shadows.enabled = true;
        },
    },
    StepRow {
        card: "Shadows",
        key: "Maps",
        name: "Shadow maps",
        steps: &SHADOW_MAP_LABELS,
        read: |settings| Some(settings.shadows.maps),
        write: |settings, index| {
            settings.shadows.maps = index;
            settings.shadows.enabled = true;
        },
    },
    StepRow {
        card: "Shadows",
        key: "Smoothing",
        name: "Edge smoothing",
        steps: &SHADOW_SMOOTHING_LABELS,
        read: |settings| Some(settings.shadows.smoothing),
        write: |settings, index| {
            settings.shadows.smoothing = index;
            settings.shadows.enabled = true;
        },
    },
    StepRow {
        card: "Shadows",
        key: "Near",
        // Not lighter or heavier either way - only where the maps hand over (see game_settings::SHADOW_NEAR)
        name: "Sharpest map reach",
        steps: &SHADOW_NEAR_LABELS,
        read: |settings| Some(settings.shadows.near),
        write: |settings, index| {
            settings.shadows.near = index;
            settings.shadows.enabled = true;
        },
    },
    StepRow {
        card: "Shadows",
        key: "OnGlass",
        name: "Shadows on glass",
        steps: &OFF_ON,
        read: |settings| Some(settings.shadows.on_glass as usize),
        write: |settings, index| {
            settings.shadows.on_glass = index == 1;
            settings.shadows.enabled = true;
        },
    },
    StepRow {
        card: "Water",
        key: "Quality",
        name: "Water quality",
        steps: &WATER_PRESETS,
        read: |settings| WaterQuality::PRESETS.iter().position(|(_, quality)| *quality == settings.water),
        write: |settings, index| settings.water = WaterQuality::PRESETS[index].1,
    },
    StepRow {
        card: "Water",
        key: "Ripples",
        name: "Ripples",
        steps: &RIPPLE_STEPS,
        read: |settings| Some(settings.water.ripples as usize),
        write: |settings, index| settings.water.ripples = index as u32,
    },
    StepRow {
        card: "Water",
        key: "Tiling",
        name: "Ripple tiling",
        steps: &TILING_STEPS,
        read: |settings| Some(settings.water.seamless as usize),
        write: |settings, index| settings.water.seamless = index == 1,
    },
    StepRow {
        card: "Water",
        key: "FarDetail",
        name: "Far sea detail",
        steps: &OFF_ON,
        read: |settings| Some(settings.water.far_detail as usize),
        write: |settings, index| settings.water.far_detail = index == 1,
    },
    StepRow {
        card: "Water",
        key: "Gusts",
        name: "Wind gusts",
        steps: &OFF_ON,
        read: |settings| Some(settings.water.gusts as usize),
        write: |settings, index| settings.water.gusts = index == 1,
    },
    StepRow {
        card: "Water",
        key: "ColorPatches",
        name: "Color patches",
        steps: &OFF_ON,
        read: |settings| Some(settings.water.color_patches as usize),
        write: |settings, index| settings.water.color_patches = index == 1,
    },
    StepRow {
        card: "Water",
        key: "ShoreFoam",
        name: "Shore foam",
        steps: &OFF_ON,
        read: |settings| Some(settings.water.shore_foam as usize),
        write: |settings, index| settings.water.shore_foam = index == 1,
    },
];

/// A `StepRow` on a `settings_row`: its slider, then the step picked. Like
/// `settings_slider_row`, pressing the slider starts a drag that
/// `update_settings_sliders` follows; it snaps from step to step.
fn step_slider_row(app: &mut App, row: StepRow) -> UiNode {
    let index = (row.read)(&GAME_SETTINGS.lock().unwrap());
    settings_row(app, row.name)
        .set_child(
            "Slider",
            slider(index.map_or(0.0, |index| row.fraction(index))).on_click(click(move |ui, app| {
                SLIDER_DRAG.with(|drag| {
                    *drag.borrow_mut() = Some(SliderDrag {
                        row_path: row.path(),
                        target: DragTarget::Step(row),
                    })
                });
                update_settings_sliders(ui, app);
            })),
        )
        .set_child(
            "Value",
            label(row.text(index))
                .set_size(SizeValue::Pixels(80.0), SizeValue::Fit)
                .set_text_color(Color::WHITE),
        )
}

/// Moves every `StepRow`'s slider and readout to what's stored - after one
/// of them changed what the others show. A row reading None (Custom) keeps
/// its slider where it was.
fn refresh_step_rows(ui: &mut impl GameUi) {
    let settings = GAME_SETTINGS.lock().unwrap();
    for row in STEP_ROWS {
        let index = (row.read)(&settings);
        let path = row.path();
        if let (Some(index), Some(slider_node)) = (index, ui.ui_node(&format!("{path}/Slider"))) {
            set_slider(slider_node, row.fraction(index));
        }
        if let Some(readout) = ui.ui_node(&format!("{path}/Value")).and_then(|n| n.as_label_mut()) {
            readout.set_text(row.text(index));
        }
    }
}

/// The Head Tracking tab. The method row is a `settings_row`; the picker and
/// Retry sit in it.
fn head_tracking_settings(app: &mut App) -> UiNode {
    head_tracking::ensure_started(app);

    UiNode::container()
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Grow, SizeValue::Fit)
        .set_gap(20.0)
        .set_child(
            "Title",
            label("Head Tracking")
                .set_font_size(26.0)
                .set_text_color(Color::WHITE),
        )
        .set_child("Row", head_tracking_row(app))
}

/// One settings line: gray name on the left, whatever the caller adds on the
/// right. Hovering the line draws a border around it and turns its labels
/// white. The name and the spacer are already in place; callers append the
/// control (`Control`/`Retry`, a switch, a slider).
fn settings_row(app: &mut App, name: &str) -> UiNode {
    settings_row_named(app, name, 260.0)
}

/// `settings_row` with its name column `name_width` wide - for rows that
/// share a line with something else (a card's live widget).
fn settings_row_named(app: &mut App, name: &str, name_width: f32) -> UiNode {
    UiNode::container()
        .set_orientation(Orientation::Horizontal)
        .set_background_color(Color::TRANSPARENT)
        .set_border_width(1.0)
        .set_border_color(Color::TRANSPARENT)
        .set_corner_radius(6.0)
        .set_padding(14.0)
        .set_size(SizeValue::Grow, SizeValue::Fit)
        .set_child_anchor(Anchor::Start, Anchor::Center)
        .set_gap(16.0)
        .set_transition(80.0)
        .on_hover(|style| {
            style
                .set_border_color(Color::Rgba(255, 255, 255, 160))
                .set_text_color(Color::WHITE)
        })
        .set_child(
            "Name",
            label(name)
                .set_size(SizeValue::Pixels(name_width), SizeValue::Fit)
                .set_text_color(METHOD_TEXT),
        )
        .set_child("Spacer", grow_spacer())
}

fn head_tracking_row(app: &mut App) -> UiNode {
    settings_row(app, "Tracking method")
        .set_child("Control", head_tracking_control(app))
        .set_child("Retry", retry_button(app))
}

fn head_tracking_control(app: &mut App) -> UiNode {
    let selected = GAME_SETTINGS.lock().unwrap().head_tracking;
    UiNode::container()
        .set_orientation(Orientation::Horizontal)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Fit, SizeValue::Fit)
        .set_child_anchor(Anchor::Start, Anchor::Center)
        .set_gap(10.0)
        .set_child(
            "Left",
            step_triangle(true, |ui, app| step_head_tracking(ui, app, -1)),
        )
        .set_child("Middle", head_tracking_value(app, selected))
        .set_child(
            "Right",
            step_triangle(false, |ui, app| step_head_tracking(ui, app, 1)),
        )
}

/// The method name with its status dot sitting just to the right of it.
fn head_tracking_value(app: &mut App, selected: HeadTrackingSource) -> UiNode {
    UiNode::container()
        .set_orientation(Orientation::Horizontal)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Fit, SizeValue::Fit)
        .set_child_anchor(Anchor::Start, Anchor::Center)
        .set_gap(8.0)
        .set_child("Name", label(selected.label()).set_text_color(METHOD_TEXT))
        .set_child("Dot", status_dot(head_tracking::source_connected(selected)))
}

/// A gray triangle in a rounded square, the same 22px and corner as Retry.
/// The square stays clear until hover, then fills white while the triangle
/// turns black. A negative corner radius is what asks the UI shader to draw
/// the triangle (see `ui_template.wgsl`); `points_left` picks the direction.
fn step_triangle(
    points_left: bool,
    on_click: impl FnMut(&mut ClickUi, &mut App) + 'static,
) -> UiNode {
    UiNode::container()
        .set_size(SizeValue::Pixels(22.0), SizeValue::Pixels(22.0))
        .set_child_anchor(Anchor::Center, Anchor::Center)
        .set_background_color(Color::TRANSPARENT)
        .set_border_width(0.0)
        .set_corner_radius(4.0)
        .set_transition(50.0)
        .on_hover(|style| {
            style
                .set_background_color(Color::WHITE)
                .set_text_color(Color::BLACK)
        })
        .on_click(click(on_click))
        .set_child(
            "Mark",
            UiNode::container()
                .set_size(SizeValue::Pixels(8.0), SizeValue::Pixels(10.0))
                .set_background_color(METHOD_TEXT)
                .set_border_width(0.0)
                .set_border_color(METHOD_TEXT)
                .set_corner_radius(if points_left { -100.0 } else { -1.0 }),
        )
}

fn step_head_tracking(ui: &mut impl GameUi, app: &mut App, delta: isize) {
    let current = GAME_SETTINGS.lock().unwrap().head_tracking;
    let index = HEAD_SOURCES
        .iter()
        .position(|source| *source == current)
        .unwrap_or(0);
    let len = HEAD_SOURCES.len() as isize;
    let next = (index as isize + delta).rem_euclid(len) as usize;
    GAME_SETTINGS.lock().unwrap().head_tracking = HEAD_SOURCES[next];
    head_tracking::selection_changed();
    refresh_head_tracking(ui, app);
}

/// White label on a clear square. Hover fills the square white and turns the
/// label black, same as the method arrows beside it - the row's own hover
/// would otherwise keep the word white and hide it on that fill.
fn retry_button(app: &mut App) -> UiNode {
    UiNode::container()
        .set_size(SizeValue::Fit, SizeValue::Pixels(22.0))
        .set_child_anchor(Anchor::Center, Anchor::Center)
        .set_padding((8.0, 0.0))
        .set_background_color(Color::TRANSPARENT)
        .set_border_width(0.0)
        .set_corner_radius(4.0)
        .set_transition(50.0)
        .on_hover(|style| {
            style
                .set_background_color(Color::WHITE)
                .set_text_color(Color::BLACK)
        })
        .on_click(click(|ui, app| {
            head_tracking::retry(app);
            refresh_head_tracking(ui, app);
        }))
        .set_child(
            "Label",
            label("Retry")
                .set_text_color(Color::WHITE)
                .set_font_size(14.0)
                .set_align(glyphon::cosmic_text::Align::Center)
                .set_size(SizeValue::Fit, SizeValue::Pixels(22.0)),
        )
}

fn status_dot(connected: bool) -> UiNode {
    UiNode::container()
        .set_size(SizeValue::Pixels(8.0), SizeValue::Pixels(8.0))
        .set_corner_radius(4.0)
        .set_background_color(if connected {
            CONNECTED_COLOR
        } else {
            DISCONNECTED_COLOR
        })
}

/// Rewrites the method name, its dot, and the Retry label when the tracker
/// changed them. No-op until something has changed, and when this section
/// isn't in the tree.
pub(crate) fn refresh_head_tracking_if_needed(ui: &mut impl GameUi, app: &mut App) {
    // The countdown has to repaint every second, not only on the click, so
    // a wait in progress refreshes even when nothing else about the tracker
    // changed this frame.
    let counting = head_tracking::retry_caption() != "Retry";
    if head_tracking::take_changed() || counting {
        refresh_head_tracking(ui, app);
    }
}

/// Rewrites the method name, its dot, and the Retry label. No-op when this
/// section isn't in the tree.
fn refresh_head_tracking(ui: &mut impl GameUi, app: &mut App) {
    let selected = GAME_SETTINGS.lock().unwrap().head_tracking;
    let name_path = "Settings/Content/Head Tracking/Row/Control/Middle/Name";
    if let Some(name) = ui.ui_node(name_path) {
        if let Some(label) = name.as_label_mut() {
            label.set_text(selected.label());
        }
    }
    let dot_path = "Settings/Content/Head Tracking/Row/Control/Middle/Dot";
    if let Some(dot) = ui.ui_node(dot_path) {
        let color = if head_tracking::source_connected(selected) {
            CONNECTED_COLOR
        } else {
            DISCONNECTED_COLOR
        };
        dot.update_style(|style| style.set_background_color(color));
    }
    let retry_path = "Settings/Content/Head Tracking/Row/Retry/Label";
    if let Some(retry) = ui.ui_node(retry_path) {
        if let Some(label) = retry.as_label_mut() {
            label.set_text(head_tracking::retry_caption());
        }
    }
}

/// A `settings_slider_row`'s values: `min` at the left end, `max` at the
/// right, snapped to `step`, and shown by `format`.
#[derive(Clone, Copy)]
struct SliderRange {
    min: f32,
    max: f32,
    step: f32,
    format: fn(f32) -> String,
}

impl SliderRange {
    fn fraction(&self, value: f32) -> f32 {
        (value - self.min) / (self.max - self.min)
    }

    /// The value at `fraction` along the slider, snapped to `step` - so the
    /// readout and the stored value agree.
    fn value_at(&self, fraction: f32) -> f32 {
        let value = self.min + fraction * (self.max - self.min);
        ((value / self.step).round() * self.step).clamp(self.min, self.max)
    }
}

/// A setting a `settings_slider_row` is being dragged on: where its slider
/// and readout are, its range, and how to store what it's dragged to.
struct SliderDrag {
    row_path: String,
    target: DragTarget,
}

/// What a slider sets: a value over a range, or one of a `StepRow`'s steps.
enum DragTarget {
    Value { range: SliderRange, write: fn(&mut GameSettings, f32) },
    Step(StepRow),
}

thread_local! {
    // The slider the mouse went down on, while the button stays held - see
    // `update_settings_sliders`.
    static SLIDER_DRAG: std::cell::RefCell<Option<SliderDrag>> = const { std::cell::RefCell::new(None) };
}

/// One setting over `range`, on a `settings_row`: a `slider` and the value
/// (as `range.format` shows it) after the name. Pressing on the slider jumps
/// it to the mouse and starts a drag that `update_settings_sliders` follows
/// every frame until the button's let go. `tab`/`key` are this row's own
/// place in the tree, as for `settings_toggle_row`. `Slider` and `Value`
/// stay direct children so that drag can find them.
fn settings_slider_row(
    app: &mut App,
    tab: &str,
    key: &str,
    name: &str,
    range: SliderRange,
    read: fn(&GameSettings) -> f32,
    write: fn(&mut GameSettings, f32),
) -> UiNode {
    let row_path = format!("Settings/Content/{tab}/{key}");
    let value = read(&GAME_SETTINGS.lock().unwrap());

    settings_row(app, name)
        .set_child(
            "Slider",
            slider(range.fraction(value)).on_click(click(move |ui, app| {
                SLIDER_DRAG.with(|drag| {
                    *drag.borrow_mut() = Some(SliderDrag {
                        row_path: row_path.clone(),
                        target: DragTarget::Value { range, write },
                    })
                });
                update_settings_sliders(ui, app);
            })),
        )
        .set_child(
            "Value",
            label(&(range.format)(value))
                .set_size(SizeValue::Pixels(80.0), SizeValue::Fit)
                .set_text_color(Color::WHITE),
        )
}

fn percent_text(value: f32) -> String {
    format!("{:.0}%", value * 100.0)
}

fn degrees_text(value: f32) -> String {
    format!("{:+.1} deg", value)
}

/// Follows a `settings_slider_row` drag: while the click that started it is
/// held, stores the value under the mouse and moves the slider/readout to
/// it; once it's let go, the drag ends. Call every frame the settings can be
/// open (main menu, and the play scene while paused).
pub(crate) fn update_settings_sliders(ui: &mut impl GameUi, app: &mut App) {
    SLIDER_DRAG.with(|drag| {
        let mut drag = drag.borrow_mut();
        let Some(active) = drag.as_ref() else { return };
        if !app.input.is_action_pressed("ui_click") {
            *drag = None;
            return;
        }

        let Some(slider_node) = ui.ui_node(&format!("{}/Slider", active.row_path)) else {
            *drag = None;
            return;
        };
        let fraction = slider_fraction_at(slider_node, app.input.mouse_x() as f32);
        match &active.target {
            DragTarget::Value { range, write } => {
                let value = range.value_at(fraction);
                set_slider(slider_node, range.fraction(value));
                write(&mut GAME_SETTINGS.lock().unwrap(), value);
                // The master volume is the engine's: pushed now (cheap - the rest of a drag's settings are read
                // where they're used)
                crate::game_settings::apply_audio(app);
                if let Some(readout) = ui
                    .ui_node(&format!("{}/Value", active.row_path))
                    .and_then(|n| n.as_label_mut())
                {
                    readout.set_text(&(range.format)(value));
                }
            }
            DragTarget::Step(row) => {
                // Snapped to the nearest step, the knob with it
                let index = (fraction * (row.steps.len() - 1) as f32).round() as usize;
                set_slider(slider_node, row.fraction(index));
                let changed = {
                    let mut settings = GAME_SETTINGS.lock().unwrap();
                    let changed = (row.read)(&settings) != Some(index);
                    if changed {
                        (row.write)(&mut settings, index);
                    }
                    changed
                };
                if changed {
                    // The ones the engine holds (shadows) take effect now; the sea reads its own each frame
                    crate::game_settings::apply(app);
                    refresh_step_rows(ui);
                }
            }
        }
    });
}

/// One on/off setting on a `settings_row`: its name beside a `toggle_switch`.
/// Clicking anywhere on the row flips it in `GAME_SETTINGS` via `flip`, then
/// re-reads it with `read` to move the switch - so the switch always shows
/// what's actually stored. The switch has no click of its own, so the row
/// still receives it. `tab`/`key` must be this row's own place in the tree
/// ("Settings/Content/{tab}/{key}"), which is how the click finds its switch.
fn settings_toggle_row(
    app: &mut App,
    tab: &str,
    key: &str,
    name: &str,
    read: fn(&GameSettings) -> bool,
    flip: fn(&mut GameSettings),
) -> UiNode {
    let switch_path = format!("Settings/Content/{tab}/{key}/Switch");
    let on = read(&GAME_SETTINGS.lock().unwrap());

    settings_row(app, name)
        .set_child("Switch", toggle_switch(on))
        .on_click(click(move |ui, app| {
            let on = {
                let mut settings = GAME_SETTINGS.lock().unwrap();
                flip(&mut settings);
                read(&settings)
            };
            // The ones the engine holds (vsync, shadows) take effect now
            crate::game_settings::apply(app);
            if let Some(switch) = ui.ui_node(&switch_path) {
                set_toggle_switch(switch, on);
            }
        }))
}

/// Which actions get a row here, grouped by job - see settings/controller.ron
/// (a curated subset of settings/input.ron's full action list: debug/UI-internal
/// actions aren't meant to be player-rebindable, so they're left out of this file
/// entirely rather than filtered here).
const CONTROLLER_ACTIONS_RON: &str = include_str!("../../../settings/controller.ron");

/// Where the Controller page lives in the tree.
const CONTROLLER_PAGE: &str = "Settings/Content/Controller";

/// One card on the Controller page: its bindings, and (for the flight
/// sections) the live widget that shows them working. `group` is the tab it
/// sits under.
#[derive(serde::Deserialize)]
struct ControllerSection {
    group: String,
    name: String,
    actions: Vec<String>,
}

fn controller_sections() -> Vec<ControllerSection> {
    ron::from_str(CONTROLLER_ACTIONS_RON).expect("Failed to parse settings/controller.ron")
}

/// The tabs, in the order the file first mentions them.
fn controller_group_names(sections: &[ControllerSection]) -> Vec<String> {
    let mut groups: Vec<String> = Vec::new();
    for section in sections {
        if !groups.contains(&section.group) {
            groups.push(section.group.clone());
        }
    }
    groups
}

/// Where `action`'s row lives inside its section's card.
fn action_row_path(section: &ControllerSection, action: &str) -> String {
    format!(
        "{CONTROLLER_PAGE}/Groups/{}/{}/Body/Rows/{action}",
        section.group, section.name
    )
}

/// Where `action`'s settings row lives, once the page is built.
pub(crate) fn controller_action_path(action: &str) -> Option<String> {
    controller_sections()
        .into_iter()
        .find(|section| section.actions.iter().any(|name| name == action))
        .map(|section| action_row_path(&section, action))
}

/// The live test widget for a section, if it has one.
fn section_viz(section: &ControllerSection) -> Option<UiNode> {
    match (section.group.as_str(), section.name.as_str()) {
        ("Flight", "Stick") => Some(controller_viz::stick()),
        ("Flight", "Rudder") => Some(controller_viz::rudder()),
        ("Flight", "Throttle") => Some(controller_viz::throttle()),
        _ => None,
    }
}

/// The tab strip over the cards: one underlined button per group.
fn controller_tabs(groups: &[String]) -> UiNode {
    let mut tabs = UiNode::container()
        .set_orientation(Orientation::Horizontal)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Grow, SizeValue::Fit)
        .set_child_anchor(Anchor::Start, Anchor::Center)
        .set_gap(6.0);
    for (index, group) in groups.iter().enumerate() {
        let target = group.clone();
        let selected = index == 0;
        let tab = button(group, move |ui, app| open_controller_group(ui, app, &target))
            .set_padding((14.0, 6.0))
            .set_border_edges(BorderEdges::BOTTOM)
            .set_border_width(2.0)
            .set_border_color(if selected { Color::WHITE } else { Color::TRANSPARENT })
            .set_text_color(if selected { Color::WHITE } else { Color::Rgb(160, 160, 160) })
            .on_hover(|style| style.set_text_color(Color::WHITE));
        tabs = tabs.set_child(group, tab);
    }
    tabs
}

/// Shows one tab's cards and underlines its button.
fn open_controller_group(ui: &mut impl GameUi, _app: &mut App, group: &str) {
    for name in controller_group_names(&controller_sections()) {
        let selected = name == group;
        if let Some(node) = ui.ui_node(&format!("{CONTROLLER_PAGE}/Groups/{name}")) {
            node.set_active(selected);
        }
        if let Some(tab) = ui.ui_node(&format!("{CONTROLLER_PAGE}/Tabs/{name}")) {
            let border = if selected { Color::WHITE } else { Color::TRANSPARENT };
            let text = if selected { Color::WHITE } else { Color::Rgb(160, 160, 160) };
            tab.update_style(|style| style.set_border_color(border).set_text_color(text));
        }
    }
}

/// One scrolling page of cards per tab; only the first starts shown.
fn controller_groups(app: &mut App) -> UiNode {
    let sections = controller_sections();
    let names = controller_group_names(&sections);
    let mut groups = UiNode::container()
        .set_orientation(Orientation::Vertical)
        .set_background_color(Color::TRANSPARENT)
        // Grow, not Fit - a bounded viewport for scroll to actually happen
        // within (see set_scrollable's own doc comment).
        .set_size(SizeValue::Grow, SizeValue::Grow);

    for (index, group) in names.iter().enumerate() {
        // Right padding reserves a gutter for the scrollbar so it doesn't
        // overlap each card's own right edge.
        let mut page = UiNode::container()
            .set_orientation(Orientation::Vertical)
            .set_background_color(Color::TRANSPARENT)
            .set_size(SizeValue::Grow, SizeValue::Grow)
            .set_padding([0.0, 0.0, 0.0, 16.0])
            .set_gap(14.0)
            .set_scrollable(true);
        for section in sections.iter().filter(|section| &section.group == group) {
            page = page.set_child(&section.name, controller_section_card(app, section));
        }
        groups = groups.set_child(group, page.active(index == 0));
    }

    groups
}

/// A card: the section's name, then its live widget (when it has one) beside
/// one row per action - see `controller_settings_section`.
fn controller_section_card(app: &mut App, section: &ControllerSection) -> UiNode {
    let mut rows = UiNode::container()
        .set_orientation(Orientation::Vertical)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Grow, SizeValue::Fit)
        .set_gap(2.0);
    for action in &section.actions {
        rows = rows.set_child(action, controller_settings_section(app, action));
    }

    let mut body = UiNode::container()
        .set_orientation(Orientation::Horizontal)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Grow, SizeValue::Fit)
        .set_child_anchor(Anchor::Start, Anchor::Start)
        .set_gap(28.0);
    if let Some(viz) = section_viz(section) {
        body = body.set_child("Viz", viz);
    }
    body = body.set_child("Rows", rows);

    UiNode::container()
        .set_orientation(Orientation::Vertical)
        .set_background_color(Color::Rgba(255, 255, 255, 8))
        .set_border_width(1.0)
        .set_border_color(Color::Rgba(255, 255, 255, 30))
        .set_corner_radius(12.0)
        .set_padding(18.0)
        .set_size(SizeValue::Grow, SizeValue::Fit)
        .set_child_anchor(Anchor::Start, Anchor::Start)
        .set_gap(14.0)
        .set_child(
            "Title",
            label(&section.name)
                .set_font_size(18.0)
                .set_text_color(Color::WHITE),
        )
        .set_child("Body", body)
}

/// Moves the flight widgets, and grows each hovered row's + button out to its
/// full width (shrinking it back once the cursor leaves). No-op when the
/// settings page isn't built.
pub(crate) fn refresh_controller_states(ui: &mut impl GameUi, app: &mut App) {
    controller_viz::update(ui, app);
    let ease = (app.time.delta_time * ADD_EASE).min(1.0);
    for section in controller_sections() {
        for action in &section.actions {
            let row = action_row_path(&section, action);
            let hovered = ui.ui_node(&row).is_some_and(|node| node.is_hovered());
            let Some(add) = ui.ui_node(&format!("{row}/Add")) else {
                continue;
            };
            let target = if hovered { ADD_WIDTH } else { 0.0 };
            let mut width = add.width();
            width += (target - width) * ease;
            if (target - width).abs() < 0.5 {
                width = target;
            }
            add.set_width(width);
            // Out of the layout altogether while shut, so it leaves no gap
            if (width > 0.0) != add.is_active() {
                add.set_active(width > 0.0);
            }
            // Fades with the width, so it is already gone when it closes
            let open = (width / ADD_WIDTH).clamp(0.0, 1.0);
            let alpha = |max: f32| (max * open).round() as u8;
            add.update_style(|style| {
                style
                    .set_background_color(Color::Rgba(255, 255, 255, alpha(28.0)))
                    .set_border_color(Color::Rgba(255, 255, 255, alpha(45.0)))
            });
            for bar in ["H", "V"] {
                if let Some(bar) = ui.ui_node(&format!("{row}/Add/{bar}")) {
                    bar.update_style(|style| {
                        style.set_background_color(Color::Rgba(255, 255, 255, alpha(230.0)))
                    });
                }
            }
        }
    }
}

/// A single action's row, in the same hover treatment as the video and
/// head-tracking lines. Clicking it selects that action for the Add input
/// and Clear input buttons at the bottom of the page. The chips on the right
/// are the keys already bound to it; they don't open the rebind modal.
fn controller_settings_section(app: &mut App, action: &str) -> UiNode {
    let mut chips = UiNode::container()
        .set_orientation(Orientation::Horizontal)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Fit, SizeValue::Fit)
        .set_child_anchor(Anchor::Start, Anchor::Center)
        .set_gap(6.0);
    for (key, chip) in controller_chip_nodes(app, action) {
        chips = chips.set_child(key, chip);
    }

    let select_name = action.to_owned();
    let add_name = action.to_owned();
    settings_row_named(app, &rebind_modal::display_name(action), 190.0)
        .set_padding(10.0)
        .set_child("Chips", chips)
        .set_child("Add", add_button(add_name))
        .on_click(click(move |ui, app| {
            select_controller_action(ui, app, &select_name)
        }))
}

/// The + at the end of a row: shut (zero wide, and out of the layout) until
/// the row is hovered, when `refresh_controller_states` grows it out. Opens
/// the rebind dialog to add an input to `action`.
fn add_button(action: String) -> UiNode {
    // A plus drawn from two bars, centered on the button
    let bar = |width: f32, height: f32| {
        UiNode::container()
            .set_size(SizeValue::Pixels(width), SizeValue::Pixels(height))
            .set_position(PositionValue::Center(0.0), PositionValue::Center(0.0))
            .set_corner_radius(1.0)
            .set_background_color(Color::Rgba(255, 255, 255, 0))
    };
    UiNode::container()
        .set_size(SizeValue::Pixels(0.0), SizeValue::Pixels(ADD_HEIGHT))
        .set_clip_children(true)
        .set_background_color(Color::Rgba(255, 255, 255, 0))
        .set_border_width(1.0)
        .set_border_color(Color::Rgba(255, 255, 255, 0))
        .set_corner_radius(8.0)
        .set_child("H", bar(12.0, 2.0))
        .set_child("V", bar(2.0, 12.0))
        .on_click(click(move |ui, app| {
            select_controller_action(ui, app, &action);
            rebind_modal::open(ui, app, &action, None);
        }))
        .active(false)
}

/// Add input and Clear input, pinned under the scrolling list. They act on
/// whichever row was clicked last.
fn controller_action_buttons(app: &mut App) -> UiNode {
    UiNode::container()
        .set_orientation(Orientation::Horizontal)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Grow, SizeValue::Fit)
        .set_child_anchor(Anchor::Start, Anchor::Center)
        .set_gap(10.0)
        .set_child(
            "Add",
            keycap_style(button("Add input", |ui, app| add_selected_input(ui, app))),
        )
        .set_child(
            "Clear",
            keycap_style(button("Clear input", |ui, app| {
                clear_selected_input(ui, app)
            })),
        )
}

fn select_controller_action(ui: &mut impl GameUi, app: &mut App, action: &str) {
    *SELECTED_CONTROLLER.lock().unwrap() = Some(action.to_owned());
    paint_controller_selection(ui, app);
}

fn add_selected_input(ui: &mut impl GameUi, app: &mut App) {
    let Some(action) = SELECTED_CONTROLLER.lock().unwrap().clone() else {
        return;
    };
    rebind_modal::open(ui, app, &action, None);
}

fn clear_selected_input(ui: &mut impl GameUi, app: &mut App) {
    let Some(action) = SELECTED_CONTROLLER.lock().unwrap().clone() else {
        return;
    };
    app.input.clear_bindings(&action);
    refresh_controller_chips(ui, app, &action);
}

/// Lights the selected row the way a video row looks while the cursor is on it,
/// and puts the others back to rest.
fn paint_controller_selection(ui: &mut impl GameUi, app: &mut App) {
    let selected = SELECTED_CONTROLLER.lock().unwrap().clone();
    for section in controller_sections() {
        for action in &section.actions {
            let path = action_row_path(&section, action);
            let on = selected.as_deref() == Some(action.as_str());
            if let Some(row) = ui.ui_node(&path) {
                let border = if on {
                    SELECTED_ROW
                } else {
                    Color::TRANSPARENT
                };
                row.update_style(|style| style.set_border_color(border));
            }
            if let Some(name) = ui.ui_node(&format!("{path}/Name")) {
                let color = if on { Color::WHITE } else { METHOD_TEXT };
                name.update_style(|style| style.set_text_color(color));
            }
            if let Some(chips) = ui.ui_node(&format!("{path}/Chips")) {
                if let Some(container) = chips.as_container_mut() {
                    let color = if on { Color::WHITE } else { CHIP_TEXT };
                    for (_, chip) in container.children_mut() {
                        chip.update_style(|style| style.set_text_color(color));
                    }
                }
            }
        }
    }
}

/// Rebuilds `action`'s chip row after a binding is added or cleared.
pub(crate) fn refresh_controller_chips(ui: &mut impl GameUi, app: &mut App, action: &str) {
    let chips = controller_chip_nodes(app, action);
    let Some(path) = controller_action_path(action).map(|path| format!("{path}/Chips")) else {
        return;
    };
    if let Some(node) = ui.ui_node(&path) {
        if let Some(container) = node.as_container_mut() {
            container.set_children(chips);
        }
    }
    paint_controller_selection(ui, app);
}

/// The "keycap" color/hover treatment shared by the settings chips (see
/// `chip_style`, below) and the rebind modal's own "Bind"/"Delete Bind"/
/// "Cancel"/"Save" buttons (see `main_menu::rebind_modal::build`) - one
/// consistent button language across every clickable element in the
/// controller-rebinding flow. Resting state reads as a "keycap": a faint
/// outline over a barely-there fill. Hover is a full inversion rather than a
/// token brightness bump - solid near-white fill, near-black text - a "this
/// key is lit up" look, not just `button()`'s own baked-in hover (a black
/// darken, which reads backward here: darkening an already-faint light-tint
/// button just fades it toward invisible instead of highlighting it) nudged
/// slightly brighter. This call's own fields win over that baked-in hover
/// wherever it sets something (see `UiNode::on_hover`'s own doc comment on
/// the merge) - here that's every field `button()`'s hover touches, so
/// nothing bleeds through from it. Its own `.set_transition(50.0)` is
/// overridden too - too fast a fade for this much bigger a color jump reads
/// as a harsh flash rather than a smooth light-up (see
/// `controller_settings_section`'s own transition-duration comment for the
/// same reasoning in more detail).
///
/// Doesn't size the node at all (beyond the padding baked into the look
/// itself) - callers that want a compact, roughly-square chip layer
/// `.set_min_width_to_height()` on top (see `chip_style`); callers that want
/// their own size (the modal's Grow-width "Bind" button) just set it directly.
pub fn keycap_style(node: UiNode) -> UiNode {
    node.set_padding((10.0, 6.0))
        .set_background_color(Color::Rgba(255, 255, 255, 28))
        .set_border_color(Color::Rgba(255, 255, 255, 45))
        .set_text_color(Color::Rgb(220, 220, 220))
        .set_align(glyphon::cosmic_text::Align::Center)
        .set_corner_radius(8.0)
        .on_hover(|s| {
            s.set_background_color(Color::Rgba(255, 255, 255, 225))
                .set_border_color(Color::WHITE)
                .set_text_color(Color::Rgb(20, 20, 20))
        })
        .set_transition(120.0)
}

/// Shared look for a binding chip (see `controller_chip_nodes`) - `keycap_style`
/// squared into a compact pill. Display only: the row click selects the action,
/// and Add input / Clear input at the bottom of the page change its bindings.
fn chip_style(node: UiNode) -> UiNode {
    keycap_style(node)
        .set_border_width(1.0)
        .set_min_width_to_height()
}

/// The chip nodes for a controller row's "Chips" child - one per current
/// binding, keyed `"chip_{index}"`. Also called by `refresh_controller_chips`
/// after a binding is added or cleared.
pub fn controller_chip_nodes(app: &mut App, action: &str) -> Vec<(String, UiNode)> {
    let bindings = app.input.action_bindings(action);
    let mut nodes = Vec::with_capacity(bindings.len());

    for (index, binding) in bindings.iter().enumerate() {
        let chip = chip_style(label(&binding.label().to_uppercase()));
        nodes.push((format!("chip_{index}"), chip));
    }

    nodes
}

/// One entry in the Play screen's level list - see `assets/levels.ron`, the
/// only data source (no code path adds/edits these at runtime, unlike the
/// controller bindings). `scene` is what `SceneManager::open_scene` expects
/// (registered in `main.rs`) - not necessarily the same string as `id`,
/// which is purely this list's own stable key (RON authoring convenience,
/// UI node paths, `SELECTED_LEVEL`). `mission_title`/`location`/
/// `mission_date` are for the in-scene mission-intro card (see
/// `play::Play`, the only other reader - via `SELECTED_LEVEL`), not this list's
/// own `name`/`description` - see `assets/levels.ron`'s own doc comment.
#[derive(Deserialize, Clone)]
struct LevelInfo {
    id: String,
    name: String,
    description: String,
    scene: String,
    mission_title: String,
    location: String,
    mission_date: String,
}

const LEVELS_RON: &str = include_str!("../../../assets/levels.ron");

fn levels() -> Vec<LevelInfo> {
    ron::from_str(LEVELS_RON).expect("Failed to parse assets/levels.ron")
}

/// Selects `id` as the current level: stages it for the "Play" button (see
/// `SELECTED_LEVEL`, which the Play button reads back to open the chosen
/// scene - see its own doc comment for why this static
/// exists at all), fills in Content's name/description text, and updates
/// every sidebar button's persistent selected-highlight with a direct style
/// write, because it needs to stay showing regardless of hover/press state.
/// No-op if `id`
/// isn't in `assets/levels.ron`.
fn show_level(ui: &mut impl GameUi, app: &mut App, id: &str) {
    let Some(level) = levels().into_iter().find(|l| l.id == id) else {
        return;
    };
    *SELECTED_LEVEL.lock().unwrap() = Some(SelectedLevel {
        scene: level.scene.clone(),
        mission_title: level.mission_title.clone(),
        location: level.location.clone(),
        mission_date: level.mission_date.clone(),
    });

    if let Some(name) = ui
        .ui_node("Play Select/Main/Content/Name")
        .and_then(|n| n.as_label_mut())
    {
        name.set_text(&level.name);
    }
    if let Some(description) = ui
        .ui_node("Play Select/Main/Content/Description")
        .and_then(|n| n.as_label_mut())
    {
        description.set_text(&level.description);
    }
    for other in levels() {
        if let Some(button) = ui.ui_node(&format!("Play Select/Main/Sidebar/List/{}", other.id)) {
            let selected = other.id == id;
            let border = if selected {
                Color::WHITE
            } else {
                Color::TRANSPARENT
            };
            let text = if selected {
                Color::WHITE
            } else {
                Color::Rgb(200, 200, 200)
            };
            button.update_style(|s| s.set_border_color(border).set_text_color(text));
        }
    }
}

/// A scrollable list of level buttons on the left (see `set_scrollable`'s own
/// doc comment - same pattern as the Controller settings list, just Pixels-
/// width instead of a sidebar-wide Grow) and a details panel on the right:
/// a placeholder preview box (no real level art exists yet - see
/// `assets/levels.ron`'s own doc comment), name, and description. Below both
/// (see `footer_button`), a single full-width "Actions" bar holds "Back" and
/// "Play" together - separated from the Sidebar/Content pair above it by a
/// top border, rather than "Back" living in the Sidebar and "Play" pinned to
/// Content's own bottom-right corner as if they belonged to two unrelated
/// sections.
fn play_select_ui(app: &mut App) -> UiNode {
    let mut level_list = UiNode::container()
        .set_orientation(Orientation::Vertical)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Grow, SizeValue::Grow)
        .set_gap(6.0)
        .set_scrollable(true);
    for level in levels() {
        let id = level.id.clone();
        let row = sidebar_button(app, &level.name, move |ui, app| show_level(ui, app, &id));
        level_list = level_list.set_child(level.id, row);
    }

    UiNode::container()
        .set_orientation(Orientation::Vertical)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Grow, SizeValue::Grow)
        .set_child(
            "Main",
            UiNode::container()
                .set_background_color(Color::TRANSPARENT)
                .set_size(SizeValue::Grow, SizeValue::Grow)
                .set_orientation(Orientation::Horizontal)
                .set_child(
                    "Sidebar",
                    UiNode::container()
                        .set_orientation(Orientation::Vertical)
                        .set_background_color(Color::TRANSPARENT)
                        // A bit wider than Settings' own 240px sidebar - level
                        // names run longer than a settings tab label.
                        .set_size(SizeValue::Pixels(320.0), SizeValue::Grow)
                        .set_padding([60.0, 20.0, 40.0, 20.0])
                        .set_child_anchor(Anchor::Start, Anchor::Start)
                        .set_gap(16.0)
                        .set_child(
                            "Title",
                            label("Select Mission")
                                .set_font_size(32.0)
                                .set_text_color(Color::WHITE),
                        )
                        .set_child("List", level_list),
                )
                .set_child(
                    "Content",
                    UiNode::container()
                        .set_orientation(Orientation::Vertical)
                        .set_background_color(Color::TRANSPARENT)
                        .set_size(SizeValue::Grow, SizeValue::Grow)
                        .set_padding([60.0, 20.0, 20.0, 60.0])
                        .set_child_anchor(Anchor::Start, Anchor::Start)
                        .set_gap(16.0)
                        .set_child(
                            "Image",
                            UiNode::container()
                                .set_background_color(Color::Rgba(255, 255, 255, 10))
                                .set_border_color(Color::Rgba(255, 255, 255, 30))
                                .set_border_width(1.0)
                                .set_corner_radius(10.0)
                                .set_size(SizeValue::Grow, SizeValue::Pixels(260.0))
                                .set_child_anchor(Anchor::Center, Anchor::Center)
                                .set_child(
                                    "Placeholder",
                                    label("No preview available")
                                        .set_text_color(Color::Rgb(140, 140, 140)),
                                ),
                        )
                        .set_child(
                            "Name",
                            label("")
                                .set_size(SizeValue::Grow, SizeValue::Fit)
                                .set_font_size(28.0)
                                .set_text_color(Color::WHITE),
                        )
                        .set_child(
                            "Description",
                            label("")
                                .set_size(SizeValue::Grow, SizeValue::Fit)
                                .set_text_color(Color::Rgb(200, 200, 200)),
                        ),
                ),
        )
        .set_child(
            "Actions",
            UiNode::container()
                .set_orientation(Orientation::Horizontal)
                .set_background_color(Color::TRANSPARENT)
                .set_border_edges(BorderEdges::TOP)
                .set_border_width(1.0)
                .set_border_color(Color::Rgba(255, 255, 255, 25))
                .set_size(SizeValue::Grow, SizeValue::Fit)
                .set_padding([20.0, 20.0, 60.0, 60.0])
                .set_child_anchor(Anchor::Start, Anchor::Center)
                .set_child(
                    "Back",
                    footer_button(app, "Back", |ui, app| show_panel(ui, app, "Main Menu")),
                )
                .set_child("Spacer", grow_spacer())
                .set_child(
                    "Play",
                    footer_button(app, "Play", |ui, app| {
                        if let Some(selected) = SELECTED_LEVEL.lock().unwrap().clone() {
                            crate::scenes::loading::scene::go_to(app, &selected.scene);
                        }
                    }),
                ),
        )
        .active(false)
}

/// "Back"/"Play" in the Play screen's shared bottom "Actions" bar (see
/// `play_select_ui`) - one shared style so the two read as equally-weighted
/// peers instead of two differently-sized buttons that happen to be near
/// each other. Generous horizontal padding (wider than `sidebar_button`'s
/// own) - "Play" specifically was clipping its own leading "P" against
/// `with_left_accent`'s left border at the tighter padding this used to have
/// - but only vertical padding actually affects button *height*, so that
/// stays close to `sidebar_button`'s own (6.0) rather than matching the
/// horizontal bump 1:1.
fn footer_button(
    app: &mut App,
    text: &str,
    on_click: impl FnMut(&mut ClickUi, &mut App) + 'static,
) -> UiNode {
    with_left_accent(button(text, on_click).set_padding((28.0, 7.0)))
}

pub fn build(scene: &mut Scene, app: &mut App) {
    let main_menu = UiNode::container()
        .set_size(SizeValue::Grow, SizeValue::Grow)
        .set_corner_radius(0.0)
        .set_background_color(Color::TRANSPARENT)
        .set_child(
            "Buttons",
            UiNode::container()
                .set_orientation(Orientation::Vertical)
                .set_size(SizeValue::Fit, SizeValue::Fit)
                .set_position(PositionValue::Start(40.0), PositionValue::Center(0.0))
                .set_child("title", label("Project Skies").set_font_size(50.0))
                .set_child(
                    "Play",
                    with_left_accent(
                        button("Play", |ui, app| show_panel(ui, app, "Play Select"))
                            .set_size(SizeValue::Grow, SizeValue::Fit),
                    ),
                )
                .set_child(
                    "Settings",
                    with_left_accent(
                        button("Settings", |ui, app| show_panel(ui, app, "Settings"))
                            .set_size(SizeValue::Grow, SizeValue::Fit),
                    ),
                )
                // Sets App::should_quit - the engine's main loop ends and
                // everything is dropped properly.
                .set_child(
                    "Quit",
                    with_left_accent(
                        button("Quit", |_, app| {
                            app.should_quit = true;
                        })
                        .set_size(SizeValue::Grow, SizeValue::Fit),
                    ),
                ),
        );

    ui_layers::add(scene, app, "Backdrop", backdrop());
    ui_layers::add(scene, app, "Main Menu", main_menu);
    let settings = settings_ui(app, |ui, app| show_panel(ui, app, "Main Menu"));
    ui_layers::add(scene, app, "Settings", settings);
    let play_select = play_select_ui(app);
    ui_layers::add(scene, app, "Play Select", play_select);
    let rebind = rebind_modal::build(app);
    ui_layers::add(scene, app, "RebindModal", rebind);
    scene.ui_on_bottom("Backdrop");
    scene.ui_on_top("RebindModal");
    // Settings opens on the name list (List is active, Content is not). A
    // section is shown only after its name is chosen.
    // Selects the first level so Content/Play aren't empty/dead the first time
    // the player opens the Play screen, before ever clicking a level button.
    if let Some(first) = levels().first() {
        show_level(scene, app, &first.id);
    }
}
