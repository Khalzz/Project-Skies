/*
    The flare and chaff dispensers: how many of each are left, what a press lets go (flares, chaff or both -
    countermeasure_mode steps through them), and a burst program in progress. countermeasure_single lets one of each
    selected go; countermeasure_program a burst of BURST_COUNT, BURST_INTERVAL apart. They come out of the dispensers
    in turn - each where it is on the jet, which way and how fast it throws them. What's let go flies on its own
    (prefabs::decoys).
*/

use nalgebra::{UnitVector3, Vector3};

// The program: how many releases, how far apart (s)
pub const BURST_COUNT: u32 = 6;
pub const BURST_INTERVAL: f32 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Countermeasure {
    Flare,
    Chaff,
}

// What a press lets go
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    Flares,
    Chaff,
    Both,
}

impl Release {
    // The next setting, round and round
    pub fn next(self) -> Release {
        match self {
            Release::Flares => Release::Chaff,
            Release::Chaff => Release::Both,
            Release::Both => Release::Flares,
        }
    }

    // For the HUD
    pub fn label(self) -> &'static str {
        match self {
            Release::Flares => "FLR",
            Release::Chaff => "CHF",
            Release::Both => "FLR+CHF",
        }
    }

    fn includes(self, kind: Countermeasure) -> bool {
        matches!(
            (self, kind),
            (Release::Both, _) | (Release::Flares, Countermeasure::Flare) | (Release::Chaff, Countermeasure::Chaff)
        )
    }
}

// One dispenser, in the jet's frame (nose -Z, +X right, +Y up): where it is, which way it throws, how fast (m/s, on
// top of the jet's own speed)
#[derive(Clone, Debug)]
pub struct Dispenser {
    pub position: Vector3<f32>,
    pub direction: UnitVector3<f32>,
    pub speed: f32,
}

impl Dispenser {
    pub fn new(position: Vector3<f32>, direction: Vector3<f32>, speed: f32) -> Dispenser {
        Dispenser {
            position,
            direction: UnitVector3::new_normalize(direction),
            speed,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Countermeasures {
    pub flares: u32,
    pub chaff: u32,
    pub capacity: (u32, u32),
    pub cartridge_mass: f32,
    pub dispensers: Vec<Dispenser>,
    pub release: Release,
    next_dispenser: usize,
    program_left: u32,
    program_timer: f32,
}

impl Countermeasures {
    pub fn new(flares: u32, chaff: u32, cartridge_mass: f32, dispensers: Vec<Dispenser>) -> Countermeasures {
        Countermeasures {
            flares,
            chaff,
            capacity: (flares, chaff),
            cartridge_mass,
            dispensers,
            release: Release::Flares,
            next_dispenser: 0,
            program_left: 0,
            program_timer: 0.0,
        }
    }

    pub fn none() -> Countermeasures {
        Countermeasures::new(0, 0, 0.0, Vec::new())
    }

    pub fn left(&self, kind: Countermeasure) -> u32 {
        match kind {
            Countermeasure::Flare => self.flares,
            Countermeasure::Chaff => self.chaff,
        }
    }

    // One of `kind` out of the next dispenser, taken off what's left; None with none left
    pub fn release(&mut self, kind: Countermeasure) -> Option<&Dispenser> {
        if self.dispensers.is_empty() {
            return None;
        }
        let count = match kind {
            Countermeasure::Flare => &mut self.flares,
            Countermeasure::Chaff => &mut self.chaff,
        };
        if *count == 0 {
            return None;
        }
        *count -= 1;
        let index = self.next_dispenser % self.dispensers.len();
        self.next_dispenser = index + 1;
        self.dispensers.get(index)
    }

    // One press: one of each kind selected that's left, and where each comes out
    pub fn release_one(&mut self) -> Vec<(Countermeasure, Dispenser)> {
        let mut released = Vec::new();
        for kind in [Countermeasure::Flare, Countermeasure::Chaff] {
            if self.release.includes(kind) {
                if let Some(dispenser) = self.release(kind).cloned() {
                    released.push((kind, dispenser));
                }
            }
        }
        released
    }

    // The program: the first release now (returned), the rest BURST_INTERVAL apart from `update`
    pub fn start_program(&mut self) -> Vec<(Countermeasure, Dispenser)> {
        self.program_left = BURST_COUNT - 1;
        self.program_timer = BURST_INTERVAL;
        self.release_one()
    }

    // The program's releases due this frame
    pub fn update(&mut self, dt: f32) -> Vec<(Countermeasure, Dispenser)> {
        if self.program_left == 0 {
            return Vec::new();
        }
        self.program_timer -= dt;
        if self.program_timer > 0.0 {
            return Vec::new();
        }
        self.program_left -= 1;
        self.program_timer += BURST_INTERVAL;
        self.release_one()
    }

    // Stops a program in progress (on the ground, or a wreck)
    pub fn stop(&mut self) {
        self.program_left = 0;
    }

    // For the HUD: "FLR 60 CHF 60 FLR"
    pub fn status(&self) -> String {
        format!("FLR {} CHF {}  {}", self.flares, self.chaff, self.release.label())
    }

    pub fn rearm(&mut self) {
        (self.flares, self.chaff) = self.capacity;
    }

    pub fn mass(&self) -> f32 {
        (self.flares + self.chaff) as f32 * self.cartridge_mass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set() -> Countermeasures {
        let down = Vector3::new(0.0, -1.0, 0.0);
        Countermeasures::new(3, 2, 0.2, vec![Dispenser::new(Vector3::x(), down, 25.0), Dispenser::new(-Vector3::x(), down, 25.0)])
    }

    fn kinds(released: Vec<(Countermeasure, Dispenser)>) -> Vec<Countermeasure> {
        released.into_iter().map(|(kind, _)| kind).collect()
    }

    #[test]
    fn a_press_lets_go_what_its_set_to() {
        let mut set = set();
        assert_eq!(kinds(set.release_one()), vec![Countermeasure::Flare]);
        set.release = Release::Both;
        assert_eq!(kinds(set.release_one()), vec![Countermeasure::Flare, Countermeasure::Chaff]);
        assert_eq!((set.flares, set.chaff), (1, 1));
        set.release = Release::Chaff;
        assert_eq!(kinds(set.release_one()), vec![Countermeasure::Chaff]);
        assert!(set.release_one().is_empty(), "none left");
    }

    #[test]
    fn the_program_lets_a_burst_go_over_time() {
        let mut set = Countermeasures::new(60, 0, 0.2, set().dispensers);
        let mut released = set.start_program().len();
        for _ in 0..180 {
            released += set.update(1.0 / 60.0).len();
        }
        assert_eq!(released, BURST_COUNT as usize);
        assert_eq!(set.flares, 60 - BURST_COUNT);
    }
}
