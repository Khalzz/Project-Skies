/*
    The gun: where its muzzle is on the jet, the rounds in its drum, how fast it fires them and how fast they leave.
    `trigger` is held or not every frame and says how many rounds went this frame; the rounds themselves fly on
    their own once they're out (see prefabs::projectile::bullet).
*/

use nalgebra::Vector3;

// The M61A1's 20 mm round leaving its barrels (m/s)
const MUZZLE_VELOCITY: f32 = 1_050.0;

#[derive(Clone, Debug)]
pub struct Gun {
    pub name: String,
    pub muzzle: Vector3<f32>, // in the jet's frame, firing along its nose (-Z)
    pub rounds: u32,
    pub capacity: u32,
    pub rounds_per_second: f32,
    pub round_mass: f32,      // kg, the whole cartridge: what the drum weighs
    pub muzzle_velocity: f32, // m/s
    firing: bool,
    cycle: f32, // the part of a round on its way, carried to the next frame
}

impl Gun {
    pub fn new(name: &str, muzzle: Vector3<f32>, capacity: u32, rounds_per_second: f32, round_mass: f32) -> Gun {
        Gun {
            name: name.to_string(),
            muzzle,
            rounds: capacity,
            capacity,
            rounds_per_second,
            round_mass,
            muzzle_velocity: MUZZLE_VELOCITY,
            firing: false,
            cycle: 0.0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.rounds == 0
    }

    // The trigger's held and there are rounds left: it's shooting this frame
    pub fn is_firing(&self) -> bool {
        self.firing
    }

    /*
        One frame of the trigger (`held`, over `dt` seconds): how many rounds left the barrels - at its rate, the
        fraction of a round carried over, so a held trigger fires exactly `rounds_per_second` - none once the drum
        is empty.
    */
    pub fn trigger(&mut self, held: bool, dt: f32) -> u32 {
        self.firing = held && !self.is_empty();
        if !self.firing {
            self.cycle = 0.0;
            return 0;
        }
        self.cycle += self.rounds_per_second * dt;
        let due = self.cycle.floor();
        self.cycle -= due;
        self.fire(due as u32)
    }

    pub fn fire(&mut self, rounds: u32) -> u32 {
        let fired = rounds.min(self.rounds);
        self.rounds -= fired;
        fired
    }

    pub fn rearm(&mut self) {
        self.rounds = self.capacity;
    }

    pub fn mass(&self) -> f32 {
        self.rounds as f32 * self.round_mass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gun() -> Gun {
        Gun::new("M61A1", Vector3::zeros(), 511, 100.0, 0.26)
    }

    #[test]
    fn a_held_trigger_fires_at_its_rate() {
        let mut gun = gun();
        let fired: u32 = (0..60).map(|_| gun.trigger(true, 1.0 / 60.0)).sum();
        assert!((99..=100).contains(&fired), "{fired} in a second");
        assert!(gun.is_firing());
    }

    #[test]
    fn it_stops_with_the_trigger_and_when_empty() {
        let mut gun = gun();
        assert_eq!(gun.trigger(false, 1.0), 0);
        assert!(!gun.is_firing());
        assert_eq!(gun.trigger(true, 10.0), 511, "only what's in the drum");
        assert_eq!(gun.trigger(true, 1.0), 0);
        assert!(!gun.is_firing());
    }
}
