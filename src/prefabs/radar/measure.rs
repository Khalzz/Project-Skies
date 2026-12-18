/*
    What a radar actually measures when its beam paints something - never exactly where it is.

    - Range: the echo's delay, good to a few tens of meters plus a small share of the distance.
    - Angle: where in the beam the echo came from, good to a share of the beam's width - so the error in meters
      grows with the distance (a 4 deg beam, 8 %: about 0.3 deg, 170 m at 30 km).
    - Closure: the echo's doppler shift, how fast it's coming toward the radar (m/s, + closing) - a pulse-doppler
      radar measures this directly and well, a few m/s.

    The contact table (contacts.rs) smooths these noisy paints into a track: its position and velocity.
*/

use nalgebra::Vector3;
use rand::Rng;
use serde::Deserialize;

/// How noisy a radar's measurements are.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct NoiseSpec {
    /// The range's error (m), one standard deviation, at any distance...
    #[serde(default = "default_range_m")]
    pub range_m: f32,
    /// ...plus this share of the distance.
    #[serde(default = "default_range_share")]
    pub range_share: f32,
    /// The angle's error, as a share of the beam's width (or height, up and down).
    #[serde(default = "default_angle_share")]
    pub angle_share: f32,
    /// The closure's error (m/s).
    #[serde(default = "default_closure_mps")]
    pub closure_mps: f32,
}

fn default_range_m() -> f32 {
    30.0
}
fn default_range_share() -> f32 {
    0.002
}
fn default_angle_share() -> f32 {
    0.08
}
fn default_closure_mps() -> f32 {
    3.0
}

impl Default for NoiseSpec {
    fn default() -> Self {
        NoiseSpec {
            range_m: default_range_m(),
            range_share: default_range_share(),
            angle_share: default_angle_share(),
            closure_mps: default_closure_mps(),
        }
    }
}

impl NoiseSpec {
    /// No noise at all: measures exactly.
    pub const EXACT: NoiseSpec = NoiseSpec { range_m: 0.0, range_share: 0.0, angle_share: 0.0, closure_mps: 0.0 };
}

/// One paint's measurement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measurement {
    /// Where the echo says it is.
    pub position: Vector3<f32>,
    /// How fast it's coming toward the radar (m/s, + closing), from the doppler.
    pub closure: f32,
}

impl Measurement {
    /// Exactly where it is, not moving - for tests.
    pub fn at(position: Vector3<f32>) -> Measurement {
        Measurement { position, closure: 0.0 }
    }
}

/// A normally distributed number, mean 0, standard deviation 1 (Box-Muller).
fn gaussian(rng: &mut impl Rng) -> f32 {
    let u: f32 = rng.gen_range(1e-7..1.0);
    let v: f32 = rng.gen::<f32>();
    (-2.0 * u.ln()).sqrt() * (std::f32::consts::TAU * v).cos()
}

/// What a radar at `radar` moving at `radar_velocity`, its beam `beam` wide and tall (rad), measures of a target at
/// `target` moving at `target_velocity`.
pub fn measure(
    rng: &mut impl Rng,
    noise: &NoiseSpec,
    beam: (f32, f32),
    radar: Vector3<f32>,
    radar_velocity: Vector3<f32>,
    target: Vector3<f32>,
    target_velocity: Vector3<f32>,
) -> Measurement {
    let offset = target - radar;
    let distance = offset.norm();
    let Some(line) = offset.try_normalize(1e-3) else {
        return Measurement { position: target, closure: 0.0 };
    };
    let closure = -(target_velocity - radar_velocity).dot(&line) + gaussian(rng) * noise.closure_mps;

    // Across and up the line of sight, for the angle errors
    let across = line.cross(&Vector3::y()).try_normalize(1e-3).unwrap_or_else(Vector3::x);
    let up = across.cross(&line);
    let range = distance + gaussian(rng) * (noise.range_m + noise.range_share * distance);
    let off_across = gaussian(rng) * noise.angle_share * beam.0;
    let off_up = gaussian(rng) * noise.angle_share * beam.1;
    let direction = (line + across * off_across.tan() + up * off_up.tan()).normalize();
    Measurement { position: radar + direction * range.max(0.0), closure }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, SeedableRng};

    #[test]
    fn exact_noise_measures_exactly_and_the_closure_is_the_doppler() {
        let mut rng = StdRng::seed_from_u64(1);
        let target = Vector3::new(0.0, 0.0, -20_000.0);
        // Head on, both at 250 m/s: closing at 500
        let seen = measure(&mut rng, &NoiseSpec::EXACT, (0.07, 0.07), Vector3::zeros(), Vector3::new(0.0, 0.0, -250.0), target, Vector3::new(0.0, 0.0, 250.0));
        assert!((seen.position - target).norm() < 0.01);
        assert!((seen.closure - 500.0).abs() < 0.01);
    }

    #[test]
    fn the_error_grows_with_the_distance_and_stays_near_its_spread() {
        let mut rng = StdRng::seed_from_u64(7);
        let noise = NoiseSpec::default();
        let beam = 4f32.to_radians();
        let error = |rng: &mut StdRng, distance: f32| {
            let target = Vector3::new(0.0, 0.0, -distance);
            let total: f32 = (0..400)
                .map(|_| (measure(rng, &noise, (beam, beam), Vector3::zeros(), Vector3::zeros(), target, Vector3::zeros()).position - target).norm())
                .sum();
            total / 400.0
        };
        let near = error(&mut rng, 5_000.0);
        let far = error(&mut rng, 50_000.0);
        assert!(far > near * 3.0, "near {near}, far {far}");
        // About 0.3 deg across and up at 50 km: a few hundred meters, not kilometers
        assert!(far > 100.0 && far < 1_000.0, "far {far}");
    }
}
