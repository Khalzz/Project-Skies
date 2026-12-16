/*
    The landing gear handle, on the left of the instrument panel: it moves with the pilot's hand (the lever),
    and the light in its knob tells what the gear itself is doing:

    - orange-red: the gear is moving, or not where the handle says (unsafe)
    - off (the knob's own grey): locked where the handle says, up or down

    The model's "LandingGearLever" mesh is the handle, pivoting at its origin at the panel, modelled down,
    lying back toward the pilot. Its "Light" material is the knob's lamp, drawn by emissive_tint.wgsl.
*/

use nalgebra::{UnitQuaternion, Vector3};
use pankarta_software::prelude::{Material, Model};

use crate::prefabs::aircraft::airframe::landing_gear::landing_gear::GearState;
use crate::prefabs::aircraft::flight_controls::controls::gear::GearLever;

pub const MESH: &str = "LandingGearLever"; // in f16.glb

const SHADER: &str = "emissive_tint"; // assets/shaders/emissive_tint.wgsl
const TRAVEL: f32 = 30.0; // degrees from down to up, about the jet's sideways axis, knob up
const RATE: f32 = 240.0; // degrees per second the hand moves it
const WARNING: [f32; 3] = [1.0, 0.22, 0.03]; // the lamp's orange-red, linear

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum HandleLight {
    Off,
    Red,
}

#[derive(Clone, Copy, Debug)]
pub struct GearHandle {
    angle: f32, // degrees up from down
    pub light: HandleLight,
}

impl GearHandle {
    pub fn new(lever: GearLever) -> GearHandle {
        GearHandle {
            angle: if lever == GearLever::Up { TRAVEL } else { 0.0 },
            light: HandleLight::Off,
        }
    }

    // Every step: the handle toward the lever, the light from where the gear is
    pub fn update(&mut self, lever: GearLever, state: GearState, dt: f32) {
        let target = if lever == GearLever::Up { TRAVEL } else { 0.0 };
        let step = RATE * dt;
        self.angle += (target - self.angle).clamp(-step, step);

        let agrees = matches!((lever, state), (GearLever::Up, GearState::Up) | (GearLever::Down, GearState::Down));
        self.light = if agrees { HandleLight::Off } else { HandleLight::Red };
    }

    // The handle where it is, and with `lit` its light
    pub fn place(&self, model: &mut Model, lit: bool) {
        let Some(mesh) = model.mesh_mut(MESH) else { return };
        // Knob up is a turn back about +X: the knob points aft (+Z), and +X turns +Z toward -Y
        let swing = UnitQuaternion::from_axis_angle(&Vector3::x_axis(), -self.angle.to_radians());
        mesh.transform.rotation = swing * mesh.original_transform().rotation;
        if !lit {
            return;
        }

        let (color, lit) = match self.light {
            HandleLight::Off => ([0.0; 3], 0.0),
            HandleLight::Red => (WARNING, 1.0),
        };
        model.set_part_material(MESH, Material::shader(SHADER).param("tint", [color[0], color[1], color[2], lit]));
    }
}
