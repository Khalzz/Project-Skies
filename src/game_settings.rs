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
    /// Video: each aircraft's name (from the level's map.ron) shown over it
    /// - see `play::flight_manager::update_name_tags`.
    pub show_aircraft_names: bool,
    /// Video: the cockpit HUD is a plate fixed on the jet. Rolling the camera
    /// or sliding it in x, y, or z leaves the plate where it is.
    pub hud_stays_with_jet: bool,
    /// Video: frames wait for the screen's refresh - no tearing, the frame
    /// rate capped at the screen's. Off, it draws as fast as it can. Pushed
    /// to the renderer by `apply`.
    pub vsync: bool,
    /// Video: how sharp and far-reaching the sun's shadows are (or none) -
    /// see `ShadowQuality::shadows`. Pushed to the renderer by `apply`.
    pub shadow_quality: ShadowQuality,
    /// Head tracking: which program to read the head from. The live tracker
    /// and whether it started live in the `head_tracking` module, not here.
    pub head_tracking: HeadTrackingSource,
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

/// The Shadow quality picker's choices, worst to best.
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

    pub fn label(self) -> &'static str {
        match self {
            ShadowQuality::Off => "Off",
            ShadowQuality::Low => "Low",
            ShadowQuality::Medium => "Medium",
            ShadowQuality::High => "High",
            ShadowQuality::Ultra => "Ultra",
        }
    }

    /*
        What the renderer gets for each. Each map is resolution² x 4 bytes, twice over (the one read
        and the cached still casters'): 1024 = 4 MB, 2048 = 16 MB, 4096 = 64 MB a map.

        High is the base: 4 maps over 40 m, the nearest reaching 0.5 m (the panel and consoles) and
        each (40 / 0.5)^(1/3) = 4.3x the one before - ~0.5 m, 2.2 m, 9 m, 40 m. At 4096 texels a
        texel is ~0.3 mm in the nearest. Edges fade over ~2.4 texels (softness 2), or 1.5 cm, whichever is wider -
        so the cockpit's close-up shadows end smoothly however fine the map. Nothing past 40 m casts.
        512 MB in all.

        Low and Medium are the same layout at a quarter and half the texels, with the same 1.5 cm fade
        (where that's more than 3 texels the next map is read instead, so close shadows stay smooth).
        Ultra keeps High's sharpness and reaches 4 km in 6 maps ((4000 / 0.5)^(1/5) = 6x apart), so
        hills, buildings and the other jets cast too - 768 MB.
    */
    pub fn shadows(self) -> Shadows {
        let high = Shadows {
            enabled: true,
            resolution: 4096,
            softness: 2.0,
            blur: 0.0, // meters
            distance: 40.0,
            cascades: 4,
            near: 0.5,
            on_transparent: true,
            filter: ShadowFilter::Grid,
        };
        match self {
            ShadowQuality::Off => Shadows {
                enabled: false,
                ..high
            },
            ShadowQuality::Low => Shadows {
                resolution: 1024,
                softness: 1.0,
                ..high
            },
            ShadowQuality::Medium => Shadows {
                resolution: 2048,
                softness: 1.5,
                ..high
            },
            ShadowQuality::High => high,
            ShadowQuality::Ultra => Shadows {
                distance: 4_000.0,
                cascades: 6,
                ..high
            },
        }
    }
}

/// What the renderer's shadows should be now, from the picked quality.
pub fn shadows() -> Shadows {
    GAME_SETTINGS.lock().unwrap().shadow_quality.shadows()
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
    show_aircraft_names: true,
    hud_stays_with_jet: true,
    // The engine's own default
    vsync: true,
    shadow_quality: ShadowQuality::High,
    head_tracking: default_head_tracking(),
});

/// Pushes the settings the engine itself holds (not read by gameplay code
/// each frame) to it - called whenever the Settings menu changes one.
pub fn apply(app: &mut App) {
    let (vsync, shadows) = {
        let settings = GAME_SETTINGS.lock().unwrap();
        (settings.vsync, settings.shadow_quality.shadows())
    };
    app.renderer.set_vsync(vsync);
    // Only re-made when the maps' size or count changed (see set_shadows)
    if app.renderer.shadows() != shadows {
        app.renderer.set_shadows(shadows);
    }
}
