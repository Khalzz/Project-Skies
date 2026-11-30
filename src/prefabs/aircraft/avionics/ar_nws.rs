/*
    The AR/NWS indicator, on the glareshield right of the HUD: three lights for the air refueling
    receptacle and the nose wheel steering, which share a button on the stick.

    - RDY: the receptacle's open, ready for the boom
    - AR/NWS: air refueling engaged in the air, nose wheel steering engaged on the ground
    - DISC: the boom disconnected

    There's no air refueling yet, so only AR/NWS lights: when the nose wheel steering is engaged.

    Its face's mask (f16.glb "ar_nws"): blue RDY, green AR/NWS, red DISC - see lamps.rs.
*/

use pankarta_software::prelude::Model;

use crate::prefabs::aircraft::avionics::lamps::{self, Lamp, AMBER, GREEN};

pub const MESH: &str = "ar_nws"; // in f16.glb

#[derive(Default, Clone, Copy)]
pub struct ArNws {
    pub ready: bool,
    pub engaged: bool,
    pub disconnect: bool,
}

impl ArNws {
    // `nws`: the nose wheel steering engaged
    pub fn update(&mut self, nws: bool) {
        *self = ArNws { ready: false, engaged: nws, disconnect: false };
    }

    pub fn place(&self, model: &mut Model) {
        lamps::place(model, MESH, [Lamp::new(AMBER, self.disconnect), Lamp::new(GREEN, self.engaged), Lamp::new(GREEN, self.ready)]);
    }
}
