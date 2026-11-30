/*
    Cockpit indicator lamps. A face's emissive map (from the model) is a mask with a lamp per channel,
    red, green and blue - each drawn by lamp_mask.wgsl in its own colour, lit or not.
*/

use pankarta_software::prelude::{Material, Model};

const SHADER: &str = "lamp_mask"; // assets/shaders/lamp_mask.wgsl

pub const RED: [f32; 3] = [1.0, 0.08, 0.05];
pub const GREEN: [f32; 3] = [0.1, 1.0, 0.15];
pub const AMBER: [f32; 3] = [1.0, 0.55, 0.05];

#[derive(Clone, Copy)]
pub struct Lamp {
    pub color: [f32; 3],
    pub on: bool,
}

impl Lamp {
    pub fn new(color: [f32; 3], on: bool) -> Lamp {
        Lamp { color, on }
    }

    fn param(&self) -> [f32; 4] {
        [self.color[0], self.color[1], self.color[2], if self.on { 1.0 } else { 0.0 }]
    }
}

// The model's mesh `mesh` drawn as the lamps in its mask's red, green and blue channels
pub fn place(model: &mut Model, mesh: &str, [red, green, blue]: [Lamp; 3]) {
    model.set_part_material(
        mesh,
        Material::shader(SHADER)
            .param("red", red.param())
            .param("green", green.param())
            .param("blue", blue.param()),
    );
}
