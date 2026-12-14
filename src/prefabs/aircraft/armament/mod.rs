/*
    Armament: the weapons built into the aircraft, not hung on it - the gun and the flare and chaff dispensers.
    Only what's in them changes (rounds, cartridges); what hangs on the hardpoints is the loadout (prefabs::loadout).
*/

pub mod countermeasures;
pub mod gun;

pub use countermeasures::{Countermeasure, Countermeasures, Dispenser, Release};
pub use gun::Gun;

pub struct Armament {
    pub gun: Option<Gun>,
    pub countermeasures: Countermeasures,
}

impl Armament {
    pub fn none() -> Armament {
        Armament { gun: None, countermeasures: Countermeasures::none() }
    }

    pub fn with_gun(mut self, gun: Gun) -> Armament {
        self.gun = Some(gun);
        self
    }

    pub fn with_countermeasures(mut self, countermeasures: Countermeasures) -> Armament {
        self.countermeasures = countermeasures;
        self
    }

    // What the rounds and cartridges weigh, carried at the center of mass
    pub fn mass(&self) -> f32 {
        self.gun.as_ref().map_or(0.0, Gun::mass) + self.countermeasures.mass()
    }

    pub fn rearm(&mut self) {
        if let Some(gun) = self.gun.as_mut() {
            gun.rearm();
        }
        self.countermeasures.rearm();
    }
}
