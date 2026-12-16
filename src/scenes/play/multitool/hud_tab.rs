//! The multitool's HUD tab: the layout of the HUD of the aircraft the camera's on (avionics::hud::HudLayout) and where the cockpit's eye is, which is
//! what decides where the gun cross falls on the glass. "Print" gives the values as code.

use pankarta_software::prelude::*;
use pankarta_software::ui::ui_node::UiNode;

use crate::prefabs::aircraft::aircraft::Aircraft;
use crate::prefabs::aircraft::avionics::avionics::Avionics;
use crate::prefabs::aircraft::avionics::hud::{Hud, HudLayout};
use crate::prefabs::camera::camera::Camera;
use crate::prefabs::camera::camera_view::{CameraKind, CameraView};
use crate::ui::label;

use super::{column, heading, name, row, show_value, step_row, value_row, Commands, STEPS};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Value {
    Scale,
    ShiftX,
    ShiftY,
    CrossX,
    CrossY,
    CrossSize,
    ArcX,
    ArcY,
    ArcRadius,
    EyeHeight,
    EyeAft,
}

// The rows, under their headings
const SECTIONS: [(&str, &[(Value, &str)]); 4] = [
    ("Layout", &[(Value::Scale, "Scale"), (Value::ShiftX, "Right"), (Value::ShiftY, "Up")]),
    (
        "Gun cross (0, 0 is where the rounds go)",
        &[(Value::CrossX, "Right"), (Value::CrossY, "Up"), (Value::CrossSize, "Size")],
    ),
    (
        "Attitude arc (dogfight page, key 3)",
        &[(Value::ArcX, "Right"), (Value::ArcY, "Up"), (Value::ArcRadius, "Radius")],
    ),
    (
        "Pilot's eye (moves the cross on the glass)",
        &[(Value::EyeHeight, "Eye up"), (Value::EyeAft, "Eye aft")],
    ),
];

#[derive(Clone)]
pub(super) enum Command {
    Step(usize),
    Change(Value, f32), // a step down or up (-1, 1)
    Follow,
    System,
    Reload,
    Reset,
    Print,
}

pub(super) struct HudTab {
    step: usize,
    eye_before: Option<(String, CameraView)>, // the jet's cockpit view as it was before the eye was first moved
    printed: String,
}

impl HudTab {
    pub fn new() -> Self {
        Self { step: 0, eye_before: None, printed: String::new() }
    }

    pub fn run(&mut self, command: Command, scene: &mut Scene) {
        match command {
            Command::Step(step) => self.step = step,
            Command::Change(value, way) => self.change(value, STEPS[self.step] * way, scene),
            Command::Follow => with_hud(scene, |hud| hud.layout.follows_camera = !hud.layout.follows_camera),
            Command::System => {
                with_avionics(scene, |avionics| avionics.use_displays = !avionics.use_displays);
            }
            Command::Reload => {
                let plane = "f16";
                let mut result = Ok(());
                with_avionics(scene, |avionics| result = avionics.reload_displays(plane));
                self.printed = match result {
                    Ok(()) => "hud.ron loaded".to_owned(),
                    Err(error) => {
                        println!("{error}");
                        "hud.ron has errors (console)".to_owned()
                    }
                };
            }
            Command::Reset => {
                with_hud(scene, |hud| hud.layout = hud.base_layout);
                if let Some((id, before)) = self.eye_before.take() {
                    with_cockpit(scene, &id, |view| *view = before);
                }
            }
            Command::Print => {
                println!("{:#?}", layout_of(scene).unwrap_or(HudLayout::F16));
                if let Some(view) = watched(scene).and_then(|id| cockpit(scene, &id)) {
                    println!("cockpit eye: offset y {:.3}, z {:.3}", view.offset.y, view.offset.z);
                }
                self.printed = "Printed to the console".to_owned();
            }
        }
    }

    fn change(&mut self, value: Value, step: f32, scene: &mut Scene) {
        if matches!(value, Value::EyeHeight | Value::EyeAft) {
            let Some(id) = watched(scene) else { return };
            let Some(before) = cockpit(scene, &id) else { return };
            if self.eye_before.as_ref().is_none_or(|(jet, _)| *jet != id) {
                self.eye_before = Some((id.clone(), before));
            }
            // The point looked at goes with the eye: still looking straight along the nose
            with_cockpit(scene, &id, |view| {
                if value == Value::EyeHeight {
                    view.offset.y += step;
                    view.look_at.y += step;
                } else {
                    view.offset.z += step;
                    view.look_at.z += step;
                }
            });
            return;
        }
        let angle = step * 10.0;
        with_hud(scene, |hud| change_layout(&mut hud.layout, value, step, angle));
    }

    pub fn signature(&self, scene: &Scene) -> String {
        let follows = layout_of(scene).is_some_and(|layout| layout.follows_camera);
        format!("{:?} {} {follows} {} {}", watched(scene), self.step, self.printed, uses_displays(scene))
    }

    pub fn build(&self, scene: &Scene, commands: &Commands) -> UiNode {
        let command = |command| super::Command::Hud(command);
        let follows = layout_of(scene).is_some_and(|layout| layout.follows_camera);
        let from_file = uses_displays(scene);
        let mut body = column()
            .set_child(
                "system",
                row()
                    .set_child("name", name("HUD and helmet drawn by"))
                    .set_child("toggle", commands.choice(if from_file { "hud.ron" } else { "hud.rs" }, from_file, command(Command::System)))
                    .set_child("reload", commands.button("Reload hud.ron", command(Command::Reload))),
            )
            .set_child("steps", step_row(commands, self.step, |step| command(Command::Step(step))));
        for (title, rows) in SECTIONS {
            body = body.set_child(title, heading(title));
            for &(value, text) in rows {
                body = body.set_child(
                    format!("{value:?}"),
                    value_row(commands, text, |way| command(Command::Change(value, way))),
                );
            }
        }
        body.set_child(
            "follow",
            row()
                .set_child("name", name("Follows camera"))
                .set_child("toggle", commands.choice(if follows { "On" } else { "Off" }, follows, command(Command::Follow))),
        )
        .set_child(
            "actions",
            row()
                .set_child("reset", commands.button("Reset HUD", command(Command::Reset)))
                .set_child("print", commands.button("Print values", command(Command::Print)))
                .set_child("printed", label(&self.printed).set_font_size(13.0)),
        )
    }

    // The numbers, into their labels
    pub fn refresh(&self, scene: &mut Scene) {
        let layout = layout_of(scene).unwrap_or(HudLayout::F16);
        let view = watched(scene).and_then(|id| cockpit(scene, &id));
        for (value, _) in SECTIONS.iter().flat_map(|(_, rows)| rows.iter()) {
            let text = match value {
                Value::Scale => format!("{:.2}", layout.scale),
                Value::ShiftX => format!("{:+.1} deg", layout.shift_x),
                Value::ShiftY => format!("{:+.1} deg", layout.shift_y),
                Value::CrossX => format!("{:+.1} deg", layout.cross_x),
                Value::CrossY => format!("{:+.1} deg", layout.cross_y),
                Value::CrossSize => format!("{:.2}", layout.cross_size),
                Value::ArcX => format!("{:+.1} deg", layout.arc_x),
                Value::ArcY => format!("{:+.1} deg", layout.arc_y),
                Value::ArcRadius => format!("{:.1} deg", layout.arc_radius),
                Value::EyeHeight => view.map_or("-".to_owned(), |view| format!("{:.3} m", view.offset.y)),
                Value::EyeAft => view.map_or("-".to_owned(), |view| format!("{:.3} m", view.offset.z)),
            };
            show_value(scene, &format!("{value:?}"), &text);
        }
    }
}

// The unit the camera's on
fn watched(scene: &Scene) -> Option<String> {
    scene.get_node("Camera")?.get_behavior::<Camera>()?.following().map(str::to_owned)
}

fn cockpit(scene: &Scene, id: &str) -> Option<CameraView> {
    let aircraft = scene.get_node(id)?.get_behavior::<Aircraft>()?;
    aircraft.cameras.of(CameraKind::FirstPerson).first().copied()
}

fn with_cockpit(scene: &mut Scene, id: &str, change: impl FnOnce(&mut CameraView)) {
    let view = scene
        .get_node_mut(id)
        .and_then(|node| node.get_behavior_mut::<Aircraft>())
        .and_then(|aircraft| aircraft.cameras.of_mut(CameraKind::FirstPerson).first_mut());
    if let Some(view) = view {
        change(view);
    }
}

fn change_layout(layout: &mut HudLayout, value: Value, step: f32, angle: f32) {
    match value {
            Value::Scale => layout.scale = (layout.scale + step).clamp(0.2, 3.0),
            Value::ShiftX => layout.shift_x += angle,
            Value::ShiftY => layout.shift_y += angle,
            Value::CrossX => layout.cross_x += angle,
            Value::CrossY => layout.cross_y += angle,
            Value::CrossSize => layout.cross_size = (layout.cross_size + step).clamp(0.1, 5.0),
            Value::ArcX => layout.arc_x += angle,
            Value::ArcY => layout.arc_y += angle,
            Value::ArcRadius => layout.arc_radius = (layout.arc_radius + angle).clamp(1.0, 30.0),
            Value::EyeHeight | Value::EyeAft => {}
    }
}

fn uses_displays(scene: &Scene) -> bool {
    watched(scene)
        .and_then(|id| scene.get_node(&id)?.get_behavior::<Aircraft>().map(|aircraft| aircraft.avionics.use_displays))
        .unwrap_or(false)
}

fn with_avionics(scene: &mut Scene, change: impl FnOnce(&mut Avionics)) {
    let Some(id) = watched(scene) else { return };
    if let Some(aircraft) = scene.get_node_mut(&id).and_then(|node| node.get_behavior_mut::<Aircraft>()) {
        change(&mut aircraft.avionics);
    }
}

fn layout_of(scene: &Scene) -> Option<HudLayout> {
    let id = watched(scene)?;
    Some(scene.get_node(&id)?.get_behavior::<Aircraft>()?.avionics.hud.layout)
}

fn with_hud(scene: &mut Scene, change: impl FnOnce(&mut Hud)) {
    let Some(id) = watched(scene) else { return };
    if let Some(aircraft) = scene.get_node_mut(&id).and_then(|node| node.get_behavior_mut::<Aircraft>()) {
        change(&mut aircraft.avionics.hud);
    }
}
