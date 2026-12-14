//! How much of the sea is drawn - the player's Video > Water settings. Only
//! what each pixel of water costs: the waves, the wind and the sea's colors
//! stay as `OceanSettings` made them, so every quality is the same sea.
//!
//! Measured at 1080p (RX 7800 XT, the play scene's runway, about half the
//! screen water): High, the look the sea was tuned to, takes ~0.4 ms of GPU.

use super::settings::OceanSettings;

/// How strongly the far sea is shaped by the ripple map drawn large, when
/// `far_detail` is on (OceanSettings::far_variation).
const FAR_DETAIL: f32 = 1.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WaterQuality {
    /// 0: flat water - no ripples, only its color, the sky's reflection and
    /// the sun's glint. 1 or 2: that many layers of the ripple map.
    pub ripples: u32,
    /// The ripple map tiled with no visible repeat (3 reads a layer instead
    /// of 1) - plainly tiled, its repeat shows from a few hundred meters up.
    pub seamless: bool,
    /// The open sea shaped by the ripple map drawn 64x larger, so it isn't
    /// one smooth plane far off (one more layer to read).
    pub far_detail: bool,
    /// The ripples' strength drifting across the sea in broad gusts.
    pub gusts: bool,
    /// The water's color drifting between deep and light blue in broad
    /// patches.
    pub color_patches: bool,
    /// Foam where the sea meets the shore (reads the scene's depth).
    pub shore_foam: bool,
}

impl WaterQuality {
    pub const LOW: WaterQuality = WaterQuality {
        ripples: 1,
        seamless: false,
        far_detail: false,
        gusts: false,
        color_patches: false,
        shore_foam: false,
    };
    pub const MEDIUM: WaterQuality = WaterQuality {
        ripples: 1,
        seamless: true,
        far_detail: false,
        gusts: true,
        color_patches: true,
        shore_foam: true,
    };
    /// The sea as it was tuned (OceanSettings::default's look).
    pub const HIGH: WaterQuality = WaterQuality {
        ripples: 2,
        seamless: true,
        far_detail: false,
        gusts: true,
        color_patches: true,
        shore_foam: true,
    };
    pub const ULTRA: WaterQuality = WaterQuality { far_detail: true, ..Self::HIGH };

    /// The presets, cheapest first, by name.
    pub const PRESETS: [(&'static str, WaterQuality); 4] =
        [("Low", Self::LOW), ("Medium", Self::MEDIUM), ("High", Self::HIGH), ("Ultra", Self::ULTRA)];

    /// Onto the sea's settings - only the ones that say how it's drawn.
    pub fn apply(self, settings: &mut OceanSettings) {
        settings.flat = self.ripples == 0;
        settings.ripple_layers = self.ripples.clamp(1, 2);
        settings.ripple_stochastic = self.seamless;
        settings.far_variation = if self.far_detail { FAR_DETAIL } else { 0.0 };
        settings.gusts = self.gusts;
        settings.color_patches = self.color_patches;
        settings.shore_foam = self.shore_foam;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_is_the_sea_as_tuned() {
        let tuned = OceanSettings::default();
        let mut applied = OceanSettings::default();
        WaterQuality::HIGH.apply(&mut applied);
        assert_eq!(format!("{tuned:?}"), format!("{applied:?}"));
    }
}
