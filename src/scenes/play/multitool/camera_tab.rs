//! The multitool's Camera tab: tunes the views of the unit the camera's on (its `Cameras`), live, and the cockpit
//! settings. Changes last as long as the scene: "Print" gives the view as code, for its preset.

use std::collections::HashMap;

use pankarta_software::prelude::*;
use pankarta_software::ui::ui_node::UiNode;

use crate::game_settings::{BUFFET_SHAKE_MAX, COCKPIT_VIEW_PITCH_MAX, GAME_SETTINGS, HEAD_G_REACTION_MAX};
use crate::prefabs::aircraft::aircraft::Aircraft;
use crate::prefabs::camera::camera::Camera;
use crate::prefabs::camera::camera_view::{CameraKind, CameraView};
use crate::ui::label;

use super::{column, heading, name, row, show_value, step_row, value_row, Commands, STEPS};

const KINDS: [(CameraKind, &str); 3] = [
    (CameraKind::FirstPerson, "Cockpit"),
    (CameraKind::ThirdPerson, "Third person"),
    (CameraKind::Cinematic, "Cinematic"),
];
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Value {
    OffsetX,
    OffsetY,
    OffsetZ,
    LookX,
    LookY,
    LookZ,
    Fov,
    ViewAngle,
    HeadG,
    Buffet,
}

const VIEW_VALUES: [(Value, &str); 7] = [
    (Value::OffsetX, "Position X (right)"),
    (Value::OffsetY, "Position Y (up)"),
    (Value::OffsetZ, "Position Z (aft)"),
    (Value::LookX, "Look at X"),
    (Value::LookY, "Look at Y"),
    (Value::LookZ, "Look at Z"),
    (Value::Fov, "Field of view"),
];
const COCKPIT_VALUES: [(Value, &str); 3] =
    [(Value::ViewAngle, "View angle"), (Value::HeadG, "Head G reaction"), (Value::Buffet, "Buffet shake")];

#[derive(Clone)]
pub(super) enum Command {
    Kind(CameraKind),
    Index(usize),
    Step(usize),
    Change(Value, f32), // a step down or up (-1, 1)
    Reset,
    Print,
}

// The view being tuned: whose, which kind, which of them
type Chosen = (String, usize, usize);

pub(super) struct CameraTab {
    step: usize,
    originals: HashMap<Chosen, CameraView>, // each view as it was before the first change, for Reset
    printed: String,
}

impl CameraTab {
    pub fn new() -> Self {
        Self { step: 1, originals: HashMap::new(), printed: String::new() }
    }

    pub fn run(&mut self, command: Command, scene: &mut Scene) {
        match command {
            Command::Kind(kind) => with_camera(scene, |camera| camera.show(kind, 0)),
            Command::Index(index) => with_camera(scene, |camera| {
                let (kind, _) = camera.view_selection();
                camera.show(kind, index);
            }),
            Command::Step(step) => self.step = step,
            Command::Change(value, way) => self.change(value, way, scene),
            Command::Reset => {
                let Some(chosen) = chosen(scene) else { return };
                if let Some(original) = self.originals.get(&chosen).copied() {
                    with_view(scene, |view| *view = original);
                    with_camera(scene, Camera::reset_zoom);
                }
            }
            Command::Print => {
                let Some(view) = view(scene) else { return };
                let vector = |v: Vector3<f32>| format!("Vector3::new({:.3}, {:.3}, {:.3})", v.x, v.y, v.z);
                println!(
                    "CameraView {{\n    offset: {},\n    look_at: {},\n    fov: {:.1},\n}},",
                    vector(view.offset),
                    vector(view.look_at),
                    view.fov
                );
                self.printed = "Printed to the console".to_owned();
            }
        }
    }

    fn change(&mut self, value: Value, way: f32, scene: &mut Scene) {
        let step = STEPS[self.step] * way;
        {
            let mut settings = GAME_SETTINGS.lock().unwrap();
            match value {
                Value::ViewAngle => {
                    settings.cockpit_view_pitch_deg =
                        (settings.cockpit_view_pitch_deg + step * 10.0).clamp(-COCKPIT_VIEW_PITCH_MAX, COCKPIT_VIEW_PITCH_MAX);
                    return;
                }
                Value::HeadG => {
                    settings.head_g_reaction = (settings.head_g_reaction + step).clamp(0.0, HEAD_G_REACTION_MAX);
                    return;
                }
                Value::Buffet => {
                    settings.buffet_shake = (settings.buffet_shake + step).clamp(0.0, BUFFET_SHAKE_MAX);
                    return;
                }
                _ => {}
            }
        }
        let (Some(chosen), Some(before)) = (chosen(scene), view(scene)) else { return };
        self.originals.entry(chosen).or_insert(before);
        with_view(scene, |view| match value {
            Value::OffsetX => view.offset.x += step,
            Value::OffsetY => view.offset.y += step,
            Value::OffsetZ => view.offset.z += step,
            Value::LookX => view.look_at.x += step,
            Value::LookY => view.look_at.y += step,
            Value::LookZ => view.look_at.z += step,
            Value::Fov => view.fov = (view.fov + step * 10.0).clamp(5.0, 120.0),
            _ => {}
        });
        // The camera keeps its own zoom: taken back from the view
        if value == Value::Fov {
            with_camera(scene, Camera::reset_zoom);
        }
    }

    pub fn signature(&self, scene: &Scene) -> String {
        let (id, kind, index) = chosen(scene).unwrap_or_default();
        format!("{id} {kind} {index} {} {} {}", count(scene), self.step, self.printed)
    }

    pub fn build(&self, scene: &Scene, commands: &Commands) -> UiNode {
        let command = |command| super::Command::Camera(command);
        let Some((id, kind, index)) = chosen(scene) else {
            return column().set_child("none", label("The camera is on no aircraft"));
        };
        let count = count(scene);

        let mut kinds = row();
        for (at, (view_kind, text)) in KINDS.into_iter().enumerate() {
            kinds = kinds.set_child(text, commands.choice(text, at == kind, command(Command::Kind(view_kind))));
        }
        let views = row()
            .set_child("name", name("View"))
            .set_child("previous", commands.button("<", command(Command::Index((index + count - 1) % count))))
            .set_child("number", label(&format!("{} of {count}", index + 1)).set_font_size(15.0))
            .set_child("next", commands.button(">", command(Command::Index((index + 1) % count))));
        let steps = step_row(commands, self.step, |step| command(Command::Step(step)));
        let value_row = |value: Value, text: &str| {
            value_row(commands, text, |way| command(Command::Change(value, way)))
        };

        let mut body = column()
            .set_child("unit", label(&format!("On {id}")).set_font_size(15.0))
            .set_child("kinds", kinds)
            .set_child("views", views)
            .set_child("steps", steps);
        for (value, text) in VIEW_VALUES {
            body = body.set_child(format!("{value:?}"), value_row(value, text));
        }
        body = body
            .set_child(
                "actions",
                row()
                    .set_child("reset", commands.button("Reset view", command(Command::Reset)))
                    .set_child("print", commands.button("Print as code", command(Command::Print)))
                    .set_child("printed", label(&self.printed).set_font_size(13.0)),
            )
            .set_child("cockpit", heading("Cockpit (every jet)"));
        for (value, text) in COCKPIT_VALUES {
            body = body.set_child(format!("{value:?}"), value_row(value, text));
        }
        body
    }

    // The numbers, into their labels
    pub fn refresh(&self, scene: &mut Scene) {
        let Some(view) = view(scene) else { return };
        let (pitch, head, buffet) = {
            let settings = GAME_SETTINGS.lock().unwrap();
            (settings.cockpit_view_pitch_deg, settings.head_g_reaction, settings.buffet_shake)
        };
        for (value, _) in VIEW_VALUES.into_iter().chain(COCKPIT_VALUES) {
            let text = match value {
                Value::OffsetX => format!("{:.3} m", view.offset.x),
                Value::OffsetY => format!("{:.3} m", view.offset.y),
                Value::OffsetZ => format!("{:.3} m", view.offset.z),
                Value::LookX => format!("{:.3} m", view.look_at.x),
                Value::LookY => format!("{:.3} m", view.look_at.y),
                Value::LookZ => format!("{:.3} m", view.look_at.z),
                Value::Fov => format!("{:.1} deg", view.fov),
                Value::ViewAngle => format!("{pitch:+.1} deg"),
                Value::HeadG => format!("{:.0}%", head * 100.0),
                Value::Buffet => format!("{:.0}%", buffet * 100.0),
            };
            show_value(scene, &format!("{value:?}"), &text);
        }
    }
}

fn with_camera(scene: &mut Scene, change: impl FnOnce(&mut Camera)) {
    if let Some(camera) = scene.get_node_mut("Camera").and_then(|node| node.get_behavior_mut::<Camera>()) {
        change(camera);
    }
}

fn camera(scene: &Scene) -> Option<&Camera> {
    scene.get_node("Camera")?.get_behavior::<Camera>()
}

// How many views of the kind being shown the unit has
fn count(scene: &Scene) -> usize {
    let Some(camera) = camera(scene) else { return 0 };
    let (kind, _) = camera.view_selection();
    camera
        .following()
        .and_then(|id| scene.get_node(id))
        .and_then(|node| node.get_behavior::<Aircraft>())
        .map_or(0, |aircraft| aircraft.cameras.of(kind).len())
}

fn chosen(scene: &Scene) -> Option<Chosen> {
    let camera = camera(scene)?;
    let (kind, index) = camera.view_selection();
    let count = count(scene);
    let id = camera.following()?.to_owned();
    let kind = KINDS.iter().position(|(view_kind, _)| *view_kind == kind)?;
    (count > 0).then(|| (id, kind, if index < count { index } else { 0 }))
}

fn view(scene: &Scene) -> Option<CameraView> {
    let (id, kind, index) = chosen(scene)?;
    let aircraft = scene.get_node(&id)?.get_behavior::<Aircraft>()?;
    aircraft.cameras.of(KINDS[kind].0).get(index).copied()
}

fn with_view(scene: &mut Scene, change: impl FnOnce(&mut CameraView)) {
    let Some((id, kind, index)) = chosen(scene) else { return };
    let view = scene
        .get_node_mut(&id)
        .and_then(|node| node.get_behavior_mut::<Aircraft>())
        .and_then(|aircraft| aircraft.cameras.of_mut(KINDS[kind].0).get_mut(index));
    if let Some(view) = view {
        change(view);
    }
}
