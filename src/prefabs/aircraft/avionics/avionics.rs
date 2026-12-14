/*
    Avionics: the electronics between the sensors and the pilot. For now the head-up display (see hud.rs), the
    helmet-mounted display (hmd.rs)
    and the glareshield lights: the AOA indexer (aoa_indexer.rs) and AR/NWS (ar_nws.rs), and the weapons system: the weapon
    picked, the seeker, the trigger (weapons.rs); later the MFDs, the radar...
*/

use crate::prefabs::aircraft::avionics::aoa_indexer::AoaIndexer;
use crate::prefabs::aircraft::avionics::ar_nws::ArNws;
use crate::prefabs::aircraft::airframe::landing_gear::landing_gear::GearState;
use crate::prefabs::aircraft::avionics::gear_handle::GearHandle;
use crate::prefabs::aircraft::avionics::hmd::Hmd;
use crate::prefabs::aircraft::avionics::hud::Hud;
use crate::prefabs::aircraft::avionics::weapons::Weapons;
use crate::prefabs::aircraft::flight_controls::controls::gear::GearLever;
use pankarta_software::prelude::Model;
use crate::prefabs::aircraft::sensors::sensors::Sensors;

pub struct Avionics {
    pub hud: Hud,
    pub hmd: Hmd,
    pub aoa_indexer: AoaIndexer,
    pub ar_nws: ArNws,
    pub gear_handle: GearHandle,
    pub weapons: Weapons,
}

impl Avionics {
    pub fn new(hud: Hud, hmd: Hmd) -> Avionics {
        Avionics {
            hud,
            hmd,
            aoa_indexer: AoaIndexer::default(),
            ar_nws: ArNws::default(),
            gear_handle: GearHandle::new(GearLever::Down),
            weapons: Weapons::new(),
        }
    }

    // Every physics step, after the sensors read; `gear`: the gear handle and where the gear is, `nws`: the
    // nose wheel steering engaged; `dt`: the step's seconds
    pub fn update(&mut self, sensors: &Sensors, gear: (GearLever, GearState), nws: bool, dt: f32) {
        let gear_down = gear.0 == GearLever::Down;
        self.hud.update(sensors, gear_down, dt);
        self.aoa_indexer.update(sensors, gear_down);
        self.ar_nws.update(nws);
        self.gear_handle.update(gear.0, gear.1, dt);
    }

    // The cockpit's lights and handles onto the model. The lights only on the player's jet (`lit`): seen
    // from outside nobody sees them, and each jet with lights of its own is drawn apart from the others
    pub fn place(&self, model: &mut Model, lit: bool) {
        if lit {
            self.aoa_indexer.place(model);
            self.ar_nws.place(model);
        }
        self.gear_handle.place(model, lit);
    }
}
