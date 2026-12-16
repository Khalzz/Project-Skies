//! The multitool (F9, "toggle_multitool"): a panel of development menus over the running game - one tab each,
//! built from the game's own UI pieces (crate::ui) and the engine's widgets.
//!
//! While it's open the mouse is the panel's: it doesn't turn or zoom the camera, or fire. The keys still fly.
//!
//! The panel is rebuilt from `MultiTool`'s state whenever what it shows changes (see `signature`); values that
//! move on their own are only written into their labels. A click queues a `Command`, run by `update`, which has
//! the whole scene. A new menu is a `Tab` variant with its `build` here.

use std::sync::{Arc, Mutex};

use pankarta_software::prelude::*;
use pankarta_software::ui::ui_node::UiNode;
use pankarta_software::ui::ui_transform::{Anchor, Orientation, PositionValue, SizeValue};

use crate::ext::input::set_mouse_in_ui;
use crate::ext::ui_layers::{self, GameUi};
use crate::ui::{button, card, label};

use super::battleground::battleground::Battleground;

mod battleground_tab;
mod camera_tab;
mod hud_tab;

const KEY: &str = "multitool";
const PANEL_WIDTH: f32 = 470.0;
const LABEL: Color = Color::Rgb(155, 155, 155);
// A held step button: how long before it repeats, and how often then (seconds)
const HOLD_DELAY: f32 = 0.4;
const HOLD_EVERY: f32 = 0.06;
// What a press of a value's button moves it: meters and shares as they are, angles ten times that (degrees)
const STEPS: [f32; 3] = [0.01, 0.1, 1.0];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tab {
    Battleground,
    Camera,
    Hud,
}

const TABS: [(Tab, &str); 3] = [(Tab::Battleground, "Battleground"), (Tab::Camera, "Camera"), (Tab::Hud, "HUD")];

#[derive(Clone)]
enum Command {
    Tab(Tab),
    Camera(camera_tab::Command),
    Hud(hud_tab::Command),
    Battleground(battleground_tab::Command),
}

impl Command {
    // Whether holding its button down goes on doing it
    fn repeats(&self) -> bool {
        matches!(self, Command::Camera(camera_tab::Command::Change(..)) | Command::Hud(hud_tab::Command::Change(..)))
    }
}

// What the panel's clicks leave for the next `update`
#[derive(Clone, Default)]
struct Commands(Arc<Mutex<Vec<Command>>>);

impl Commands {
    fn push(&self, command: Command) {
        self.0.lock().unwrap().push(command);
    }

    fn take(&self) -> Vec<Command> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }

    // A button that queues `command`
    fn button(&self, text: &str, command: Command) -> UiNode {
        let commands = self.clone();
        button(text, move |_, _| commands.push(command.clone())).set_font_size(15.0)
    }

    // A button of a choice: lit while it's the one picked
    fn choice(&self, text: &str, picked: bool, command: Command) -> UiNode {
        let node = self.button(text, command);
        if picked {
            node.set_border_color(Color::WHITE).set_text_color(Color::WHITE)
        } else {
            node.set_border_color(Color::Rgba(255, 255, 255, 30))
        }
    }
}

pub struct MultiTool {
    open: bool,
    tab: Tab,
    commands: Commands,
    camera: camera_tab::CameraTab,
    hud: hud_tab::HudTab,
    held: Option<(Command, f32)>, // the button held down, and the seconds to its next repeat
    battleground: battleground_tab::BattlegroundTab,
    built: Option<String>, // the signature of the panel that's up
}

impl MultiTool {
    pub fn new() -> Self {
        // A scene opened again starts with it closed
        set_mouse_in_ui(false);
        Self {
            open: false,
            tab: Tab::Camera,
            commands: Commands::default(),
            camera: camera_tab::CameraTab::new(),
            hud: hud_tab::HudTab::new(),
            held: None,
            battleground: battleground_tab::BattlegroundTab::new(),
            built: None,
        }
    }

    // Every frame, paused or not (it hides under the pause menu)
    pub fn update(&mut self, scene: &mut Scene, app: &mut App, battleground: &mut Battleground) {
        if app.time.is_paused() {
            scene.set_ui_visible(KEY, false);
            return;
        }
        if app.input.is_action_just_pressed("toggle_multitool") {
            self.open = !self.open;
            set_mouse_in_ui(self.open);
            app.window.set_cursor_locked(!self.open);
            if !self.open {
                ui_layers::remove(scene, app, KEY);
                self.built = None;
                self.held = None;
            }
        }
        if !self.open {
            return;
        }
        // Whatever locked it again (the pause menu closing)
        if app.window.is_cursor_locked() {
            app.window.set_cursor_locked(false);
        }

        for command in self.commands.take() {
            if command.repeats() {
                self.held = Some((command.clone(), HOLD_DELAY));
            }
            self.run(command, scene, app, battleground);
        }
        self.hold(scene, app, battleground);

        let signature = format!(
            "{:?} {}",
            self.tab,
            match self.tab {
                Tab::Camera => self.camera.signature(scene),
                Tab::Hud => self.hud.signature(scene),
                Tab::Battleground => self.battleground.signature(scene, battleground),
            }
        );
        if self.built.as_ref() != Some(&signature) || !scene.has_ui(KEY) {
            let panel = self.build(scene, battleground);
            ui_layers::add(scene, app, KEY, panel);
            scene.ui_on_top(KEY);
            self.built = Some(signature);
        }
        scene.set_ui_visible(KEY, true);
        match self.tab {
            Tab::Camera => self.camera.refresh(scene),
            Tab::Hud => self.hud.refresh(scene),
            Tab::Battleground => {}
        }
    }

    fn run(&mut self, command: Command, scene: &mut Scene, app: &mut App, battleground: &mut Battleground) {
        match command {
            Command::Tab(tab) => {
                self.tab = tab;
                self.held = None;
            }
            Command::Camera(command) => self.camera.run(command, scene),
            Command::Hud(command) => self.hud.run(command, scene),
            Command::Battleground(command) => self.battleground.run(command, scene, app, battleground),
        }
    }

    // A value's button kept down goes on stepping
    fn hold(&mut self, scene: &mut Scene, app: &mut App, battleground: &mut Battleground) {
        let Some((command, wait)) = self.held.take() else { return };
        if !app.input.is_action_pressed("ui_click") {
            return;
        }
        let mut wait = wait - app.time.delta_time;
        if wait <= 0.0 {
            self.run(command.clone(), scene, app, battleground);
            wait = HOLD_EVERY;
        }
        self.held = Some((command, wait));
    }

    fn build(&self, scene: &Scene, battleground: &Battleground) -> UiNode {
        let mut tabs = row();
        for (tab, text) in TABS {
            tabs = tabs.set_child(text, self.commands.choice(text, tab == self.tab, Command::Tab(tab)));
        }
        let body = match self.tab {
            Tab::Camera => self.camera.build(scene, &self.commands),
            Tab::Hud => self.hud.build(scene, &self.commands),
            Tab::Battleground => self.battleground.build(scene, battleground, &self.commands),
        };
        let panel = card()
            .set_size(SizeValue::Pixels(PANEL_WIDTH), SizeValue::Fit)
            .set_position(PositionValue::End(-16.0), PositionValue::Center(0.0))
            .set_child_anchor(Anchor::Start, Anchor::Start)
            .set_gap(8.0)
            .set_child("title", label("Multitool  (F9)").set_font_size(20.0).set_text_color(Color::WHITE))
            .set_child("tabs", tabs)
            .set_child("body", body);
        ui_layers::screen_root().set_child("panel", panel)
    }
}

// Side by side
fn row() -> UiNode {
    UiNode::container()
        .set_orientation(Orientation::Horizontal)
        .set_size(SizeValue::Fit, SizeValue::Fit)
        .set_child_anchor(Anchor::Start, Anchor::Center)
        .set_background_color(Color::TRANSPARENT)
        .set_gap(8.0)
}

// One under the other
fn column() -> UiNode {
    UiNode::container()
        .set_orientation(Orientation::Vertical)
        .set_size(SizeValue::Grow, SizeValue::Fit)
        .set_child_anchor(Anchor::Start, Anchor::Start)
        .set_background_color(Color::TRANSPARENT)
        .set_gap(4.0)
}

fn heading(text: &str) -> UiNode {
    label(text).set_font_size(16.0).set_text_color(Color::WHITE)
}

// A row's name, so what follows lines up
fn name(text: &str) -> UiNode {
    label(text)
        .set_font_size(15.0)
        .set_text_color(LABEL)
        .set_size(SizeValue::Pixels(130.0), SizeValue::Fit)
}

// The step the value buttons move by
fn step_row(commands: &Commands, picked: usize, command: impl Fn(usize) -> Command) -> UiNode {
    let mut steps = row().set_child("name", name("Step"));
    for (at, step) in STEPS.into_iter().enumerate() {
        let text = format!("{step}");
        steps = steps.set_child(text.clone(), commands.choice(&text, at == picked, command(at)));
    }
    steps
}

// A value with a button either side; `command`: which way (-1, 1). Its number is written by `show_value`
fn value_row(commands: &Commands, text: &str, command: impl Fn(f32) -> Command) -> UiNode {
    row()
        .set_child("name", name(text))
        .set_child("down", commands.button(" - ", command(-1.0)))
        .set_child("value", label("-").set_font_size(15.0).set_size(SizeValue::Pixels(80.0), SizeValue::Fit))
        .set_child("up", commands.button(" + ", command(1.0)))
}

// Into the value of the row `key` of the tab's body
fn show_value(scene: &mut Scene, key: &str, text: &str) {
    let path = format!("{KEY}/panel/body/{key}/value");
    if let Some(label) = scene.ui_node(&path).and_then(|node| node.as_label_mut()) {
        label.set_text(text);
    }
}
