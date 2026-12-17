//! The pause menu (Escape): main_menu's gradient backdrop with the buttons over it, plus "Settings", main_menu's
//! settings panel (its own element, reached as "Settings/...").
//!
//! Paused is time scale 0: the engine runs no physics steps (so no fixed_update) and every delta_time is 0. The
//! behaviors that read input in `update` check `app.time.is_paused()` themselves.

use std::sync::atomic::{AtomicBool, Ordering};

use pankarta_software::prelude::*;
use pankarta_software::ui::ui_node::UiNode;
use pankarta_software::ui::ui_transform::{Orientation, PositionValue, SizeValue};

use crate::ext::ui_layers::{self, GameUi};
use crate::scenes::main_menu::{rebind_modal, ui as main_menu_ui};
use crate::ui::{button, label, with_left_accent};

pub const PAUSE_MENU: &str = "pause_menu";
const BUTTONS: &str = "pause_menu/Buttons";
const SETTINGS: &str = "Settings";
const REBIND_MODAL: &str = "RebindModal"; // main_menu's rebind dialog (see rebind_modal::MODAL_KEY)
// The sandbox's debug readout, top left: under the backdrop's gradient it's only clutter
const DEBUG_UI: &str = "UI";

// The buttons or the settings; the backdrop stays up for both
fn show_panel(ui: &mut impl GameUi, panel: &str) {
    for id in [BUTTONS, SETTINGS] {
        if let Some(node) = ui.ui_node(id) {
            node.set_active(id == panel);
        }
    }
}

fn set_debug_ui_visible(ui: &mut impl GameUi, visible: bool) {
    if let Some(layer) = ui.node_mut_by_id(DEBUG_UI).and_then(|node| node.get_property_mut::<UiLayer>()) {
        layer.set_visible(visible);
    }
}

/// Whether the menu is up - the game stands still then, but a stood-still game (`frozen`) isn't the menu.
static MENU_OPEN: AtomicBool = AtomicBool::new(false);
/// F11: the simulation's clock is stopped - nothing moves, but the camera, the tools and the debug views work.
static FROZEN: AtomicBool = AtomicBool::new(false);

pub fn frozen() -> bool {
    FROZEN.load(Ordering::Relaxed)
}

/// Freezes the simulation, or lets it run again. The menu has the clock while it's up: it hands it back to this
/// when it closes.
pub fn set_frozen(app: &mut App, frozen: bool) {
    FROZEN.store(frozen, Ordering::Relaxed);
    if !is_open(app) {
        app.time.time_scale = if frozen { 0.0 } else { 1.0 };
    }
}

pub fn open(ui: &mut impl GameUi, app: &mut App) {
    MENU_OPEN.store(true, Ordering::Relaxed);
    app.time.time_scale = 0.0;
    app.window.set_cursor_locked(false);
    ui.set_ui_visible(PAUSE_MENU, true);
    show_panel(ui, BUTTONS);
    set_debug_ui_visible(ui, false);
}

// Resume, Escape again, and Restart/Back to menu (closed first, so the next scene doesn't start with time stopped)
pub fn close(ui: &mut impl GameUi, app: &mut App) {
    MENU_OPEN.store(false, Ordering::Relaxed);
    app.time.time_scale = if frozen() { 0.0 } else { 1.0 };
    app.window.set_cursor_locked(true);
    ui.set_ui_visible(PAUSE_MENU, false);
    if let Some(settings) = ui.ui_node(SETTINGS) {
        settings.set_active(false);
    }
    // A dialog left open (or a capture left listening) would come back up with the next pause
    rebind_modal::close(ui, app);
    set_debug_ui_visible(ui, true);
}

pub fn is_open(_app: &App) -> bool {
    MENU_OPEN.load(Ordering::Relaxed)
}

/*
    Escape: opens the menu; on the buttons it resumes, in the settings it goes back to the buttons, over the rebind
    dialog it cancels the dialog. Every frame while paused it also keeps the settings panel's sliders, controller
    rows and rebind dialog following.
*/
pub fn update(scene: &mut Scene, app: &mut App) {
    if app.input.is_action_just_pressed("toggle_pause_menu") {
        let in_settings = scene.ui_node_ref(SETTINGS).is_some_and(|settings| settings.is_active());
        let rebinding = scene.ui_node_ref(REBIND_MODAL).is_some_and(|modal| modal.is_active());
        if !is_open(app) {
            open(scene, app);
        } else if rebinding {
            rebind_modal::close(scene, app);
        } else if in_settings {
            show_panel(scene, BUTTONS);
        } else {
            close(scene, app);
        }
    }
    if is_open(app) {
        rebind_modal::update(scene, app);
        main_menu_ui::update_settings_sliders(scene, app);
        main_menu_ui::refresh_controller_states(scene, app);
    }
}

// Puts the menu up, hidden
pub fn spawn(scene: &mut Scene, app: &mut App) {
    let wide = |node: UiNode| with_left_accent(node.set_size(SizeValue::Grow, SizeValue::Fit));
    let buttons = UiNode::container()
        .set_orientation(Orientation::Vertical)
        // Fixed width: a Fit container would shrink round the Grow buttons and clip "Back to Main Menu"
        .set_size(SizeValue::Pixels(320.0), SizeValue::Fit)
        .set_position(PositionValue::Start(40.0), PositionValue::Center(0.0))
        .set_background_color(Color::TRANSPARENT)
        .set_child("title", label("Paused").set_font_size(50.0))
        .set_child("Resume", wide(button("Resume", |ui, app| close(ui, app))))
        .set_child(
            "Restart",
            wide(button("Restart", |ui, app| {
                close(ui, app);
                app.scene_manager.open_scene("play");
            })),
        )
        .set_child("Settings", wide(button("Settings", |ui, _app| show_panel(ui, SETTINGS))))
        .set_child(
            "MainMenu",
            wide(button("Back to Main Menu", |ui, app| {
                close(ui, app);
                app.scene_manager.open_scene("main_menu");
            })),
        );
    let menu = ui_layers::screen_root()
        .set_child("Backdrop", main_menu_ui::backdrop())
        .set_child("Buttons", buttons);
    ui_layers::add(scene, app, PAUSE_MENU, menu);
    scene.ui_on_top(PAUSE_MENU);
    scene.set_ui_visible(PAUSE_MENU, false);

    let settings = main_menu_ui::settings_ui(app, |ui, _app| show_panel(ui, BUTTONS)).active(false);
    ui_layers::add(scene, app, SETTINGS, settings);
    // Over the backdrop
    if let Some(layer) = scene.ui_layer(SETTINGS) {
        layer.set_z_index(ui_layers::ON_TOP + 1);
    }

    // The controller page's "Add input" opens this dialog, which has to be in the scene for it to show
    let rebind = rebind_modal::build(app);
    ui_layers::add(scene, app, REBIND_MODAL, rebind);
    // Over the settings
    if let Some(layer) = scene.ui_layer(REBIND_MODAL) {
        layer.set_z_index(ui_layers::ON_TOP + 2);
    }
}
