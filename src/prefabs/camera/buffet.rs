/*
    Buffet: pulling hard, the air starts to peel off the wing and what's left of it, all turbulence, shakes the jet.
    Here it only shakes the pilot's head in the cockpit: the jet itself flies the same (the drag and the lift lost
    are already in its wings), and the outside views stay still. The "Cockpit buffet shake" setting scales it.
*/

use nalgebra::{UnitQuaternion, Vector3};

// How hard it shakes (0..1) at each angle of attack (degrees), straight lines in between: the F-16's flight computer
// stops at about 25
const ONSET: [(f32, f32); 4] = [(10.0, 0.0), (15.0, 0.25), (20.0, 0.6), (25.0, 1.0)];
// The same angle shakes harder in faster air: all of it from this dynamic pressure (Pa, ~400 kt down low), and how
// it falls under it (1 evenly, higher quicker)
const FULL_PRESSURE: f32 = 26_000.0;
const PRESSURE_CURVE: f32 = 0.8;
const ANSWER: f32 = 0.12; // seconds it takes to build up or calm down

// The most it moves the head, at 100%: meters (side, up, forward) and degrees (pitch, yaw, roll)
const SHIFT: [f32; 3] = [0.002, 0.005, 0.001];
const TURN: [f32; 3] = [0.22, 0.08, 0.3];
const FREQUENCY: (f32, f32) = (9.0, 14.0); // changes of direction a second, the slow shakes and the quick ones on them

pub struct Buffet {
    strength: f32,
    time: f32,
}

impl Buffet {
    pub fn new() -> Self {
        Self { strength: 0.0, time: 0.0 }
    }

    // `alpha` in degrees, `dynamic_pressure` in Pa. On its wheels the jet doesn't buffet
    pub fn update(&mut self, alpha: f32, dynamic_pressure: f32, on_wheels: bool, dt: f32) {
        let target = if on_wheels { 0.0 } else { strength(alpha, dynamic_pressure) };
        self.strength += (target - self.strength) * (1.0 - (-dt / ANSWER).exp());
        self.time = (self.time + dt) % 1000.0;
    }

    // Where it has the head, from where it'd be: meters and a turn, in the aircraft's frame
    pub fn pose(&self, scale: f32) -> (Vector3<f32>, UnitQuaternion<f32>) {
        let amount = self.strength * scale;
        let shake = |axis: usize, most: f32| {
            let axis = axis as u32;
            let slow = noise(self.time * FREQUENCY.0, axis * 2);
            let quick = noise(self.time * FREQUENCY.1, axis * 2 + 1);
            (slow * 0.6 + quick * 0.4) * most * amount
        };
        let shift = Vector3::from_fn(|axis, _| shake(axis, SHIFT[axis]));
        let turn = Vector3::from_fn(|axis, _| shake(axis + 3, TURN[axis]).to_radians());
        (shift, UnitQuaternion::from_scaled_axis(turn))
    }
}

// How hard the air shakes the jet, 0..1
fn strength(alpha: f32, dynamic_pressure: f32) -> f32 {
    let alpha = alpha.abs();
    let mut onset = if alpha < ONSET[0].0 { ONSET[0].1 } else { ONSET[ONSET.len() - 1].1 };
    for pair in ONSET.windows(2) {
        let ((from, low), (to, high)) = (pair[0], pair[1]);
        if (from..to).contains(&alpha) {
            onset = low + (high - low) * (alpha - from) / (to - from);
        }
    }
    onset * (dynamic_pressure / FULL_PRESSURE).clamp(0.0, 1.0).powf(PRESSURE_CURVE)
}

// Smooth, never repeating (for our purposes) and different for each `seed`: -1..1, a new value every 1 of `x`
fn noise(x: f32, seed: u32) -> f32 {
    let cell = x.floor();
    let at = |offset: u32| {
        let mut hash = (cell as u32 + offset).wrapping_mul(374_761_393) ^ (seed + 1).wrapping_mul(668_265_263);
        hash = (hash ^ (hash >> 13)).wrapping_mul(1_274_126_177);
        ((hash ^ (hash >> 16)) & 0xffff) as f32 / 32_767.5 - 1.0
    };
    let t = x - cell;
    at(0) + (at(1) - at(0)) * t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAST: f32 = 26_000.0; // Pa, ~400 kt down low
    const APPROACH: f32 = 3_200.0; // ~140 kt

    #[test]
    fn it_grows_with_the_angle_of_attack_and_the_speed() {
        assert_eq!(strength(5.0, FAST), 0.0);
        assert!((strength(15.0, FAST) - 0.25).abs() < 1e-5);
        assert!(strength(15.0, FAST) < strength(20.0, FAST) && strength(20.0, FAST) < strength(25.0, FAST));
        assert_eq!(strength(40.0, FAST), 1.0);
        assert!(strength(13.0, APPROACH) < 0.05, "a landing stays smooth");
    }

    #[test]
    fn it_shakes_the_head_a_little_and_never_at_0_percent_or_on_the_wheels() {
        let mut buffet = Buffet::new();
        let (mut up, mut roll) = (0.0f32, 0.0f32);
        for _ in 0..1_200 {
            buffet.update(25.0, FAST, false, 1.0 / 120.0);
            let (shift, turn) = buffet.pose(1.0);
            up = up.max(shift.y.abs());
            roll = roll.max(turn.scaled_axis().z.abs().to_degrees());
            let (shift, turn) = buffet.pose(0.0);
            assert!(shift.norm() == 0.0 && turn.angle() == 0.0);
        }
        assert!((0.5..=1.0).contains(&(up / SHIFT[1])) && (0.5..=1.001).contains(&(roll / TURN[2])), "{up} {roll}");
        for _ in 0..240 {
            buffet.update(25.0, FAST, true, 1.0 / 120.0);
        }
        assert!(buffet.pose(1.0).0.norm() < 1e-6);
    }
}
