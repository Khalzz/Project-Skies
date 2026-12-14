//! The ocean's wave field - one set of waves, generated from a real wind-sea
//! spectrum, drawn by the ocean shader (assets/shaders/ocean.wgsl, through
//! its material's params - see `OceanWaves::params`). The waves are visual
//! only: gameplay treats the water as a flat plane at the sea's rest level
//! (`OceanWaves::sea_level`).
//!
//! Two groups of waves:
//! - geometry waves (`OceanSettings::geometry_waves`) - Gerstner waves that
//!   actually move the water mesh's vertices: height, plus a sideways push
//!   toward each crest (`choppiness`) that sharpens crests and flattens
//!   troughs like real wind waves;
//! - detail waves (`OceanSettings::detail_waves`) - shorter than the mesh can
//!   resolve, so they only bend the per-pixel normal (ripples, glints).
//!
//! Wavelengths are spread (log-spaced, jittered) across the band the wind
//! actually builds, directions are spread around the wind, and every
//! wavelength is unrelated to the others - so the sum never repeats, at any
//! distance. Amplitudes and speeds follow the Pierson-Moskowitz spectrum and
//! deep-water dispersion (longer waves travel faster), so a single wind
//! speed sets a believable sea state.
//!
//! Precision: phases are computed on the CPU in f64, relative to the camera,
//! every frame (`OceanWaves::params`) - the GPU only ever multiplies small
//! camera-relative distances, so waves stay crisp arbitrarily far from the
//! world origin, and the clock never wraps.

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use super::settings::OceanSettings;

pub(super) const GRAVITY: f64 = 9.81;
/// Phillips constant of the Pierson-Moskowitz spectrum.
pub(super) const PM_ALPHA: f64 = 0.0081;

/// Must match `MAX_WAVES` in ocean.wgsl.
pub(super) const MAX_WAVES: usize = 80;

#[derive(Clone, Copy, Debug)]
struct Wave {
    /// Unit travel direction in the XZ plane.
    direction: [f64; 2],
    /// Wavenumber, 2*PI / wavelength.
    k: f64,
    /// Angular frequency (deep-water dispersion: sqrt(g * k)).
    omega: f64,
    amplitude: f64,
    /// Gerstner steepness - how far this wave pushes the surface sideways
    /// toward its crests (0 = plain sine wave).
    steepness: f64,
    phase: f64,
}

impl Wave {
    fn wavelength(&self) -> f64 {
        TAU / self.k
    }

    /// Phase at world point (x, z), time t.
    fn phase_at(&self, x: f64, z: f64, t: f64) -> f64 {
        self.k * (self.direction[0] * x + self.direction[1] * z) - self.omega * t + self.phase
    }
}

pub(super) struct OceanWaves {
    settings: OceanSettings,
    geometry: Vec<Wave>,
    detail: Vec<Wave>,
    /// Added to every height, so the surface sits around this level instead
    /// of dipping below Y=0 - 3 standard deviations of the geometry waves'
    /// height, which troughs essentially never exceed. Also the flat plane
    /// gameplay treats as the water (see `sea_level`).
    base_height: f64,
    /// Typical crest height (2 standard deviations) - the shader maps
    /// -this..+this onto its deep..light color ramp.
    color_height_scale: f64,
    /// Seconds since this ocean was created, scaled by `time_scale`.
    time: f64,
}

impl OceanWaves {
    pub fn new(settings: OceanSettings) -> Self {
        let mut rng = StdRng::seed_from_u64(settings.seed);
        let geometry_count = settings.geometry_waves.min(MAX_WAVES);
        let detail_count = settings.detail_waves.min(MAX_WAVES - geometry_count);

        let wind = settings.wind_speed.max(0.5) as f64;
        // Pierson-Moskowitz peak - where most of the wind's energy sits.
        let peak_omega = 0.855 * GRAVITY / wind;
        let peak_wavelength = TAU * GRAVITY / (peak_omega * peak_omega);

        // Geometry band: from the mesh's floor up to where the spectrum's
        // long side has faded out (~2.5x the peak). Detail band: from its
        // own floor up to where geometry waves take over.
        let geometry_min = settings.geometry_min_wavelength as f64;
        let geometry_max = (peak_wavelength * 2.5).max(geometry_min * 1.5);
        let detail_min = settings.detail_min_wavelength as f64;

        let mut geometry = Self::generate(&mut rng, &settings, peak_omega, geometry_min, geometry_max, geometry_count);
        let detail = Self::generate(&mut rng, &settings, peak_omega, detail_min, geometry_min, detail_count);

        // Gerstner steepness split evenly across the geometry waves (each
        // one's k*a*Q adds up to `choppiness` in total) - keeps the sum from
        // folding over as long as choppiness stays under 1.
        let choppiness = settings.choppiness.clamp(0.0, 1.0) as f64;
        let wave_count = geometry.len().max(1) as f64;
        for wave in &mut geometry {
            let ka = wave.k * wave.amplitude;
            wave.steepness = if ka > 0.0 { choppiness / (ka * wave_count) } else { 0.0 };
        }

        // Each wave's variance is a^2 / 2 - their sum is the surface's.
        let variance: f64 = geometry.iter().map(|wave| wave.amplitude * wave.amplitude * 0.5).sum();
        let deviation = variance.sqrt();

        Self {
            settings,
            geometry,
            detail,
            base_height: deviation * 3.0,
            color_height_scale: (deviation * 2.0).max(1e-3),
            time: 0.0,
        }
    }

    /// `count` waves across [min_wavelength, max_wavelength]: log-spaced
    /// bins, one wave per bin at a random point inside it (so no two
    /// wavelengths line up), direction spread around the wind, random phase,
    /// amplitude carrying its bin's share of the spectrum's energy.
    ///
    /// Shortest to longest - the shader relies on it: it walks them longest
    /// first and stops at the first one too short to show (ocean.wgsl's
    /// gerstner and surface_waves).
    fn generate(rng: &mut StdRng, settings: &OceanSettings, peak_omega: f64, min_wavelength: f64, max_wavelength: f64, count: usize) -> Vec<Wave> {
        if count == 0 || max_wavelength <= min_wavelength {
            return Vec::new();
        }
        let (log_min, log_max) = (min_wavelength.ln(), max_wavelength.ln());
        let bin = (log_max - log_min) / count as f64;
        let omega_of = |wavelength: f64| (GRAVITY * TAU / wavelength).sqrt();

        (0..count).map(|i| {
            let (low, high) = ((log_min + bin * i as f64).exp(), (log_min + bin * (i + 1) as f64).exp());
            let wavelength = rng.gen_range(low..high);
            let k = TAU / wavelength;
            let omega = omega_of(wavelength);
            // Shorter wavelength = higher frequency, so the bin's frequency
            // width runs high..low.
            let bin_omega = omega_of(low) - omega_of(high);

            let spectrum = PM_ALPHA * GRAVITY * GRAVITY * omega.powi(-5) * (-1.25 * (peak_omega / omega).powi(4)).exp();
            let amplitude = (2.0 * spectrum * bin_omega).sqrt() * settings.amplitude_scale as f64;

            let angle = settings.wind_direction as f64 + Self::spread_angle(rng, settings.directional_spread as f64);
            Wave {
                direction: [angle.cos(), angle.sin()],
                k,
                omega,
                amplitude,
                steepness: 0.0,
                phase: rng.gen_range(0.0..TAU),
            }
        }).collect()
    }

    /// Angle off the wind, drawn with density ~ cos(angle)^spread over
    /// -90..90 degrees (rejection sampling).
    pub(super) fn spread_angle(rng: &mut StdRng, spread: f64) -> f64 {
        loop {
            let angle = rng.gen_range(-std::f64::consts::FRAC_PI_2..std::f64::consts::FRAC_PI_2);
            if rng.gen::<f64>() <= angle.cos().max(0.0).powf(spread) {
                return angle;
            }
        }
    }

    pub fn settings(&self) -> &OceanSettings {
        &self.settings
    }

    /// Only for what changes how the sea's drawn, not the waves (see
    /// WaterQuality::apply) - they were made from these settings once.
    pub(super) fn settings_mut(&mut self) -> &mut OceanSettings {
        &mut self.settings
    }

    /// Advances the ocean's clock - once per frame.
    pub fn advance(&mut self, delta_time: f32) {
        self.time += delta_time as f64 * self.settings.time_scale as f64;
    }

    /// The sea's rest level (world Y) - the middle the waves move around.
    /// Gameplay treats the water as this flat plane (water-death check,
    /// splash); the waves themselves are visual only, nothing evaluates them
    /// on the CPU.
    pub fn sea_level(&self) -> f32 {
        self.base_height as f32
    }

    /// The slope variance of every wave together - each one's (k * a)^2 / 2,
    /// the detail waves' scaled by `detail_strength` like the shader does.
    /// The shader compares what still shows at a pixel against it (see
    /// ocean.wgsl's surface_waves) - it's the same every pixel, so it's
    /// summed once here instead.
    fn total_slope_variance(&self) -> f64 {
        let strength = self.settings.detail_strength as f64;
        let variance = |wave: &Wave, scale: f64| 0.5 * (wave.k * wave.amplitude * scale).powi(2);
        self.geometry_slope_variance() + self.detail.iter().map(|wave| variance(wave, strength)).sum::<f64>()
    }

    /// The geometry waves' share of `total_slope_variance` - what the
    /// ripple map's variance is added to when it stands in for the detail
    /// waves (see super::ripples).
    pub fn geometry_slope_variance(&self) -> f64 {
        self.geometry.iter().map(|wave| 0.5 * (wave.k * wave.amplitude).powi(2)).sum()
    }

    /// The ocean's clock (seconds, time-scaled) - what the waves and the
    /// ripple map's drift run on.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// This frame's waves for the ocean shader's `Ocean` params - `params`,
    /// `shading`, `waves` (see ocean.wgsl) - with every wave's phase already
    /// evaluated at `camera` (true world XZ) in f64 - see this module's doc
    /// comment. Each wave is two vec4s: (dir.x, dir.z, k, amplitude) and
    /// (steepness, phase at the camera, wavelength, unused).
    pub fn params(&self, camera_x: f64, camera_z: f64) -> BTreeMap<String, Vec<f32>> {
        let mut waves = vec![0.0f32; MAX_WAVES * 2 * 4];
        for (slot, wave) in self.geometry.iter().chain(self.detail.iter()).enumerate() {
            let phase = wave.phase_at(camera_x, camera_z, self.time).rem_euclid(TAU);
            waves[slot * 8..slot * 8 + 8].copy_from_slice(&[
                wave.direction[0] as f32, wave.direction[1] as f32, wave.k as f32, wave.amplitude as f32,
                wave.steepness as f32, phase as f32, wave.wavelength() as f32, 0.0,
            ]);
        }
        BTreeMap::from([
            // Flat: no waves for the shader to walk, in the mesh or per pixel.
            ("params".to_owned(), if self.settings.flat {
                vec![0.0, 0.0, self.base_height as f32, self.color_height_scale as f32]
            } else {
                vec![self.geometry.len() as f32, self.detail.len() as f32, self.base_height as f32, self.color_height_scale as f32]
            }),
            ("shading".to_owned(), vec![self.settings.choppiness, self.settings.whitecap_strength, self.settings.detail_strength, self.total_slope_variance() as f32]),
            ("waves".to_owned(), waves),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_wave_group_is_sorted_shortest_to_longest() {
        // ocean.wgsl stops at the first wave too short to show, walking each
        // group longest first - out of order, it would drop visible waves.
        // (The default sea has no geometry waves - give it some.)
        let waves = OceanWaves::new(OceanSettings { geometry_waves: 28, wind_speed: 6.0, ..OceanSettings::default() });
        for group in [&waves.geometry, &waves.detail] {
            assert!(group.windows(2).all(|pair| pair[0].wavelength() < pair[1].wavelength()));
        }
        // And every detail wave is shorter than every geometry wave.
        let longest_detail = waves.detail.last().unwrap().wavelength();
        assert!(longest_detail < waves.geometry[0].wavelength());
    }
}
