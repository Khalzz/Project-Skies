//! Player-facing settings - written by the Settings menu (see
//! `main_menu::ui::settings_ui`, shared with the in-game pause menu), read
//! by gameplay code wherever it needs them. A static for the same reason as
//! `SELECTED_LEVEL`: the menu and the scenes that read it are separate
//! scenes, with no other channel between them.
//!
//! In-memory only for now - resets to the defaults below on every launch
//! (same as rebound controls).

use std::sync::Mutex;

use pankarta_software::prelude::{App, ShadowFilter, Shadows};

use crate::prefabs::ocean::WaterQuality;

pub struct GameSettings {
    /// Video: the free camera orbits in the plane's own frame (GTA-vehicle
    /// style - behind the plane by default, turning and rolling with it)
    /// instead of the world's (see `prefabs::camera_old::Camera`'s Free mode).
    pub free_camera_follows_plane: bool,
    /// Video: how strongly the cockpit camera's head reacts to acceleration/G -
    /// 1.0 = 100% (the tuning in `prefabs::camera_old::head_motion::HEAD_MOTION`),
    /// 0.0 = a fully static head. Set by a slider, 0..HEAD_G_REACTION_MAX.
    pub head_g_reaction: f32,
    /// Video: how strongly the buffet of a hard pull shakes the cockpit view -
    /// 1.0 = 100% (the tuning in `prefabs::camera::buffet`), 0.0 = not at all.
    /// Set by a slider, 0..BUFFET_SHAKE_MAX.
    pub buffet_shake: f32,
    /// Video: the cockpit view's resting up/down angle, degrees - positive
    /// looks up over the nose, negative down at the instruments. Set by a
    /// slider, +-COCKPIT_VIEW_PITCH_MAX.
    pub cockpit_view_pitch_deg: f32,
    /// Video: each flying aircraft's team and distance shown over it - see
    /// `prefabs::unit_indicator`.
    pub show_unit_indicator: bool,
    /// Video: the info card top left - fps, the camera's position and the followed aircraft's flight data (see
    /// `scenes::play::ui`). Off by default.
    pub show_info_card: bool,
    /// Video: the cockpit HUD is a plate fixed on the jet. Rolling the camera
    /// or sliding it in x, y, or z leaves the plate where it is.
    pub hud_stays_with_jet: bool,
    /// Video: frames wait for the screen's refresh - no tearing, the frame
    /// rate capped at the screen's. Off, it draws as fast as it can. Pushed
    /// to the renderer by `apply`.
    pub vsync: bool,
    /// Video > Shadows: how sharp and far-reaching the sun's shadows are (or
    /// none) - see `ShadowSettings`. Pushed to the renderer by `apply`.
    pub shadows: ShadowSettings,
    /// Video > Water: how much of the sea is drawn - read by the sea every
    /// frame (see prefabs::ocean::Ocean::update).
    pub water: WaterQuality,
    /// Head tracking: which program to read the head from. The live tracker
    /// and whether it started live in the `head_tracking` module, not here.
    pub head_tracking: HeadTrackingSource,
    /// Controller: where the throttle lever's stops sit - see `ThrottleStops`.
    /// Read when an aircraft is made, so a change applies from the next one.
    pub throttle_stops: ThrottleStops,
    /// Audio: every sound in the game, 0..1 - the engine's master volume,
    /// pushed to it by `apply_audio`.
    pub master_volume: f32,
    /// Audio: the cockpit's own sounds (the RWR's tones), 0..1, under the
    /// master - read by the jet each frame (see `cockpit_volume`).
    pub cockpit_volume: f32,
}

/// Where the throttle lever's sections sit, as positions along its travel
/// (0..1): normal power runs from 0 up to `military`, the detent from there to
/// `afterburner` (the thrust holds at military power across it), and the
/// afterburner from there to the end of the travel. The detent's size is the
/// space between the two.
#[derive(Clone, Copy, PartialEq)]
pub struct ThrottleStops {
    /// Where normal power ends and the detent starts.
    pub military: f32,
    /// Where the detent ends and the afterburner lights.
    pub afterburner: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThrottleStop {
    Military,
    Afterburner,
}

impl ThrottleStops {
    /// An F-16 throttle's own: military power at 72%, the afterburner at 82%.
    pub const DEFAULT: ThrottleStops = ThrottleStops { military: 0.72, afterburner: 0.82 };
    /// The earliest military power can be reached.
    pub const MILITARY_MIN: f32 = 0.30;
    /// The latest the afterburner can light.
    pub const AFTERBURNER_MAX: f32 = 0.97;
    /// The smallest the detent can be.
    pub const DETENT_MIN: f32 = 0.04;

    pub fn get(&self, stop: ThrottleStop) -> f32 {
        match stop {
            ThrottleStop::Military => self.military,
            ThrottleStop::Afterburner => self.afterburner,
        }
    }

    /// Moves `stop` to `value`, as far as the other allows - it never pushes it.
    pub fn set(&mut self, stop: ThrottleStop, value: f32) {
        match stop {
            ThrottleStop::Military => {
                self.military = value.clamp(Self::MILITARY_MIN, self.afterburner - Self::DETENT_MIN)
            }
            ThrottleStop::Afterburner => {
                self.afterburner = value.clamp(self.military + Self::DETENT_MIN, Self::AFTERBURNER_MAX)
            }
        }
    }
}

/// Which head-tracking program the player picked in Settings.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HeadTrackingSource {
    TrackIr,
    OpenTrack,
}

impl HeadTrackingSource {
    pub fn label(self) -> &'static str {
        match self {
            HeadTrackingSource::TrackIr => "TrackIR",
            HeadTrackingSource::OpenTrack => "OpenTrack",
        }
    }
}

/// Video > Shadows, step by step - each an index into its list below, the
/// cheapest first. A preset (`ShadowQuality`) sets them all at once; moving
/// one on its own makes them Custom.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ShadowSettings {
    /// Off: no shadows, and nothing spent on them.
    pub enabled: bool,
    /// Each map's size - SHADOW_RESOLUTIONS.
    pub resolution: usize,
    /// How far from the camera things cast - SHADOW_DISTANCES.
    pub distance: usize,
    /// How many maps share that distance - index + 1 (SHADOW_MAP_LABELS).
    pub maps: usize,
    /// How far the edges fade - SHADOW_SMOOTHING.
    pub smoothing: usize,
    /// How far from the eye the sharpest map reaches - SHADOW_NEAR.
    pub near: usize,
    /// Whether shadows fall on glass and other see-through meshes.
    pub on_glass: bool,
}

/*
    The steps, cheapest first.

    Each map is resolution² x 4 bytes, twice over (the one read and the cached still casters'): 1024 = 4 MB,
    2048 = 16 MB, 4096 = 64 MB a map. Every map with something moving in it is put back together and drawn
    again each frame, so the size is most of what shadows cost on the GPU (measured: ~0.9 ms at High).

    The nearest map reaches 0.5 m (the panel and consoles); the others are spread between it and the
    distance, each the same times bigger - more maps, smaller steps between them, one more pass each.
    Farther, more is drawn into them (past ~40 m the other jets, hills and buildings cast too).

    The smoothing: how many texels either way an edge fades over, from one of the engine's filters
    (Shadows::softness) - under 0.5 hard, then ~1.5, ~2.4, ~3 texels; wider takes more reads.
*/
pub const SHADOW_RESOLUTIONS: [u32; 4] = [512, 1024, 2048, 4096];
pub const SHADOW_RESOLUTION_LABELS: [&str; 4] = ["512", "1024", "2048", "4096"];
pub const SHADOW_DISTANCES: [f32; 6] = [20.0, 40.0, 100.0, 400.0, 1_000.0, 4_000.0];
pub const SHADOW_DISTANCE_LABELS: [&str; 6] = ["20 m", "40 m", "100 m", "400 m", "1 km", "4 km"];
pub const SHADOW_MAP_LABELS: [&str; 6] = ["1", "2", "3", "4", "5", "6"];
pub const SHADOW_SMOOTHING: [f32; 5] = [0.0, 1.0, 1.5, 2.0, 3.0];
pub const SHADOW_SMOOTHING_LABELS: [&str; 5] = ["Hard", "Low", "Medium", "High", "Max"];
/*
    How far the sharpest map reaches from the eye. It costs nothing either way - it only moves where the maps hand
    over. The cockpit's panels are ~0.6-1 m from the eye, and its small parts (bezels, rails, a panel's edge) only
    shade right from a texel of ~1.2 mm or finer: at 0.5 m they're read from the second map (at 2048, ~2.6 mm a
    texel) and come out smudged; at 1 m they're in the first (~1.2 mm at 2048, 0.6 mm at 4096) and look right; past
    that the first map gets coarser again (2 m: ~2.4 mm at 2048) and they smudge again. So the presets use 1 m.
*/
pub const SHADOW_NEAR: [f32; 5] = [0.25, 0.5, 1.0, 1.5, 2.0];
pub const SHADOW_NEAR_LABELS: [&str; 5] = ["25 cm", "50 cm", "1 m", "1.5 m", "2 m"];

impl ShadowSettings {
    /// What the renderer gets.
    pub fn shadows(self) -> Shadows {
        Shadows {
            enabled: self.enabled,
            resolution: SHADOW_RESOLUTIONS[self.resolution.min(SHADOW_RESOLUTIONS.len() - 1)],
            softness: SHADOW_SMOOTHING[self.smoothing.min(SHADOW_SMOOTHING.len() - 1)],
            blur: 0.0, // meters
            distance: SHADOW_DISTANCES[self.distance.min(SHADOW_DISTANCES.len() - 1)],
            cascades: (self.maps.min(SHADOW_MAP_LABELS.len() - 1) + 1) as u32,
            near: SHADOW_NEAR[self.near.min(SHADOW_NEAR.len() - 1)],
            on_transparent: self.on_glass,
            filter: ShadowFilter::Grid,
        }
    }

    /// The preset these are, if they're one - None: Custom.
    pub fn quality(self) -> Option<ShadowQuality> {
        if !self.enabled {
            return Some(ShadowQuality::Off);
        }
        ShadowQuality::ALL.into_iter().find(|quality| quality.settings() == self)
    }
}

/// The Shadow quality presets, worst to best.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ShadowQuality {
    Off,
    Low,
    Medium,
    High,
    Ultra,
}

impl ShadowQuality {
    pub const ALL: [ShadowQuality; 5] = [
        ShadowQuality::Off,
        ShadowQuality::Low,
        ShadowQuality::Medium,
        ShadowQuality::High,
        ShadowQuality::Ultra,
    ];
    pub const LABELS: [&'static str; 5] = ["Off", "Low", "Medium", "High", "Ultra"];

    pub fn label(self) -> &'static str {
        Self::LABELS[self as usize]
    }

    /*
        High is the base: 4 maps of 4096 over 40 m, the nearest reaching 1 m (the whole cockpit - see
        SHADOW_NEAR) and each (40 / 1)^(1/3) = 3.4x the one before - 1 m, 3.4 m, 11.7 m, 40 m. A texel is
        ~0.6 mm in the nearest; edges fade over ~2.4 texels. Nothing past 40 m casts. 512 MB in all.

        Medium is the one tuned for 2048 in this cockpit, and the default: High's layout at half the texels.
        - The sharpest map reaches 1 m, so every panel is in it - ~1.2 mm texels. The panels' small parts (bezels,
          rails, edges) only shade right from ~1.2 mm or finer: at 50 cm they fall in the second map (~2.6 mm) and
          their shadows stand off them; at 2 m the first map itself is ~2.4 mm.
        - Edges fade over ~2.4 texels (the 5x5 filter, "High" smoothing): a texel there is a little bigger than a
          screen pixel at the panels' distance (~0.9 mm), and a fade any narrower shows its steps.
        - 4 maps over 40 m (1, 3.4, 11.7, 40 m) - the jets parked beside it shade the ground, and each map is only
          3.4x the one before, so where they hand over doesn't show. 3 maps would save a pass but jump 6x.
        - 128 MB, against High's 512 - and a quarter of the texels to draw and put back each frame, which is most
          of what shadows cost on the GPU.
        Low: 1024, edges harder - the cockpit's small shadows smudge; for weak GPUs.
        Ultra keeps High's sharpness and reaches 4 km in 6 maps ((4000 / 1)^(1/5) = 5.2x apart), so
        hills, buildings and the other jets cast too - 768 MB. Off is High's, turned off: turning
        shadows back on brings them back as they were.
    */
    pub const fn settings(self) -> ShadowSettings {
        let high = ShadowSettings { enabled: true, resolution: 3, distance: 1, maps: 3, smoothing: 3, near: 2, on_glass: true };
        match self {
            ShadowQuality::Off => ShadowSettings { enabled: false, ..high },
            ShadowQuality::Low => ShadowSettings { resolution: 1, smoothing: 1, ..high },
            ShadowQuality::Medium => ShadowSettings { resolution: 2, ..high },
            ShadowQuality::High => high,
            ShadowQuality::Ultra => ShadowSettings { distance: 5, maps: 5, ..high },
        }
    }
}

/// What the renderer's shadows should be now.
pub fn shadows() -> Shadows {
    GAME_SETTINGS.lock().unwrap().shadows.shadows()
}

/// How much of the sea is drawn now (see prefabs::ocean::WaterQuality).
pub fn water() -> WaterQuality {
    GAME_SETTINGS.lock().unwrap().water
}

/// The ends of the "Cockpit view angle" slider (degrees, either way).
pub const COCKPIT_VIEW_PITCH_MAX: f32 = 20.0;

/// The top of the "Cockpit head G reaction" slider (2.0 = 200%).
pub const HEAD_G_REACTION_MAX: f32 = 2.0;

/// The top of the "Cockpit buffet shake" slider (2.0 = 200%).
pub const BUFFET_SHAKE_MAX: f32 = 2.0;

/// What the picker shows before the player chooses, and before a tracker
/// sends a frame. TrackIR on Windows; OpenTrack everywhere else, which is
/// the only method that platform's picker offers.
const fn default_head_tracking() -> HeadTrackingSource {
    #[cfg(windows)]
    {
        HeadTrackingSource::TrackIr
    }
    #[cfg(not(windows))]
    {
        HeadTrackingSource::OpenTrack
    }
}

pub static GAME_SETTINGS: Mutex<GameSettings> = Mutex::new(GameSettings {
    free_camera_follows_plane: false,
    head_g_reaction: 1.0,
    buffet_shake: 1.0,
    cockpit_view_pitch_deg: -6.0,
    show_unit_indicator: true,
    show_info_card: false,
    hud_stays_with_jet: true,
    // Off while measuring performance (the engine's own default is on)
    vsync: false,
    shadows: ShadowQuality::Medium.settings(),
    // Low: looks decent enough here, and the cheapest (see prefabs::ocean::WaterQuality)
    water: WaterQuality::LOW,
    head_tracking: default_head_tracking(),
    throttle_stops: ThrottleStops::DEFAULT,
    master_volume: 1.0,
    cockpit_volume: 1.0,
});

/// How loud the cockpit's sounds are now, 0..1 (before the master volume).
pub fn cockpit_volume() -> f32 {
    GAME_SETTINGS.lock().unwrap().cockpit_volume
}

/// Pushes the settings the engine itself holds (not read by gameplay code
/// each frame) to it - called whenever the Settings menu changes one.
pub fn apply(app: &mut App) {
    let (vsync, shadows) = {
        let settings = GAME_SETTINGS.lock().unwrap();
        (settings.vsync, settings.shadows.shadows())
    };
    app.gpu.set_vsync(vsync);
    apply_audio(app);
    // Only re-made when the maps' size or count changed (see set_shadows)
    if app.environment.shadows() != shadows {
        app.environment.set_shadows(shadows);
    }
}

/// Pushes the master volume to the engine - its own, so a volume slider's
/// drag doesn't touch the video settings every frame.
pub fn apply_audio(app: &mut App) {
    let master = GAME_SETTINGS.lock().unwrap().master_volume;
    app.audio.set_master_volume(master);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_shadows_are_medium() {
        assert_eq!(GAME_SETTINGS.lock().unwrap().shadows, ShadowQuality::Medium.settings());
    }

    #[test]
    fn every_preset_is_found_again() {
        for quality in ShadowQuality::ALL {
            assert!(quality.settings().quality() == Some(quality), "{}", quality.label());
        }
    }
}
