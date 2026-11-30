/*
    The AOA indexer: three lamps on the glareshield, left of the HUD, for flying the approach by angle
    of attack without looking down. Only with the gear handle down (it's an approach aid).

    - upper chevron (V): AOA high - too slow, lower the nose / add power
    - donut (O): on speed
    - lower chevron (Λ): AOA low - too fast

    The F-16's on-speed band is 11-15° (13° the target). Next to the band's edges two lamps light
    together (slightly fast / slightly slow), as on a real indexer; the 0.5° overlap is an estimate.

    The face's emissive map is a mask, a lamp per channel (red: upper chevron, green: donut, blue:
    lower chevron) - see lamps.rs.
*/

use pankarta_software::prelude::Model;

use crate::prefabs::aircraft::avionics::lamps::{self, Lamp, AMBER, GREEN, RED};

use crate::prefabs::aircraft::sensors::sensors::Sensors;

pub const MESH: &str = "aoa_indexer"; // in f16.glb

const ON_SPEED: (f32, f32) = (11.0, 15.0); // degrees
const OVERLAP: f32 = 0.5; // degrees either side of a band edge where both lamps show

#[derive(Default, Clone, Copy, PartialEq)]
pub struct AoaIndexer {
    pub high: bool,
    pub on_speed: bool,
    pub low: bool,
}

impl AoaIndexer {
    pub fn update(&mut self, sensors: &Sensors, gear_down: bool) {
        let alpha = sensors.alpha;
        *self = if gear_down {
            AoaIndexer {
                high: alpha > ON_SPEED.1 - OVERLAP,
                on_speed: alpha >= ON_SPEED.0 - OVERLAP && alpha <= ON_SPEED.1 + OVERLAP,
                low: alpha < ON_SPEED.0 + OVERLAP,
            }
        } else {
            AoaIndexer::default()
        };
    }

    // Its lamps onto the model's indexer face
    pub fn place(&self, model: &mut Model) {
        lamps::place(model, MESH, [Lamp::new(RED, self.high), Lamp::new(GREEN, self.on_speed), Lamp::new(AMBER, self.low)]);
    }
}
