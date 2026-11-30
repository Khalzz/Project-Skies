/*
    Avionics: the electronics between the sensors and the pilot. For now the head-up display (see hud.rs)
    and the glareshield lights: the AOA indexer (aoa_indexer.rs) and AR/NWS (ar_nws.rs); later the MFDs, the radar, the fire control...
*/

use crate::prefabs::aircraft::avionics::aoa_indexer::AoaIndexer;
use crate::prefabs::aircraft::avionics::ar_nws::ArNws;
use crate::prefabs::aircraft::avionics::hud::Hud;
use pankarta_software::prelude::Model;
use crate::prefabs::aircraft::sensors::sensors::Sensors;

pub struct Avionics {
    pub hud: Hud,
    pub aoa_indexer: AoaIndexer,
    pub ar_nws: ArNws,
}

impl Avionics {
    pub fn new(hud: Hud) -> Avionics {
        Avionics { hud, aoa_indexer: AoaIndexer::default(), ar_nws: ArNws::default() }
    }

    // Every physics step, after the sensors read; `gear_down`: the gear handle, `nws`: the nose wheel
    // steering engaged
    pub fn update(&mut self, sensors: &Sensors, gear_down: bool, nws: bool) {
        self.hud.update(sensors);
        self.aoa_indexer.update(sensors, gear_down);
        self.ar_nws.update(nws);
    }

    // The cockpit's lights onto the model
    pub fn place(&self, model: &mut Model) {
        self.aoa_indexer.place(model);
        self.ar_nws.place(model);
    }
}
