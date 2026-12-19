/*
    How it flies through the air: the drag on its body tube by Mach (a table, straight lines between points), and
    the G its fins can pull - all of it once it's fast enough, less the slower it goes.
*/

use serde::Deserialize;

use super::positive;

/// The speed of sound Mach is worked out with - the same fixed sea-level
/// value the aircraft instruments use.
pub const SPEED_OF_SOUND: f32 = 340.29;

/// One point of the drag table.
#[derive(Clone, Debug, Deserialize)]
pub struct DragPoint {
    pub mach: f32,
    /// Drag coefficient on the body tube's cross-section.
    pub cd: f32,
}

/// `aero: ( ... )` - how it flies.
#[derive(Clone, Debug, Deserialize)]
pub struct Aero {
    /// The body tube's diameter (m) - the cross-section drag acts on.
    pub diameter: f32,
    /// Drag coefficient by Mach, in rising Mach order - straight lines
    /// between points, the end points held past either end.
    pub drag: Vec<DragPoint>,
    /// The most G it can pull, once it's fast enough (`max_g_speed`).
    pub max_g: f32,
    /// From this speed (m/s) up it can pull `max_g` - slower, its fins have
    /// less air to work with: the G falls with the square of the speed.
    pub max_g_speed: f32,
}

impl Aero {
    pub(super) fn check(&self) -> Result<(), String> {
        positive(self.diameter, "aero.diameter")?;
        if self.drag.is_empty() {
            return Err("aero.drag needs at least one point".to_owned());
        }
        if self.drag.windows(2).any(|pair| pair[1].mach <= pair[0].mach) {
            return Err("aero.drag's points have to be in rising Mach order".to_owned());
        }
        positive(self.max_g, "aero.max_g")?;
        positive(self.max_g_speed, "aero.max_g_speed")?;
        Ok(())
    }

    // The body tube's cross-section - what drag acts on (m²)
    pub fn reference_area(&self) -> f32 {
        std::f32::consts::PI * (self.diameter * 0.5).powi(2)
    }

    // Its drag coefficient at `mach` - see `drag`
    pub fn drag_coefficient(&self, mach: f32) -> f32 {
        let table = &self.drag;
        let Some(first) = table.first() else { return 0.0 };
        if mach <= first.mach {
            return first.cd;
        }
        for pair in table.windows(2) {
            if mach <= pair[1].mach {
                let t = (mach - pair[0].mach) / (pair[1].mach - pair[0].mach);
                return pair[0].cd + (pair[1].cd - pair[0].cd) * t;
            }
        }
        table.last().map(|point| point.cd).unwrap_or(0.0)
    }

    // The most G it can pull at `speed` (m/s) - see `max_g_speed`
    pub fn max_g_at(&self, speed: f32) -> f32 {
        let fraction = (speed / self.max_g_speed).clamp(0.0, 1.0);
        self.max_g * fraction * fraction
    }
}

#[cfg(test)]
mod tests {
    use crate::prefabs::projectile::spec::ProjectileSpec;

    #[test]
    fn drag_and_g_follow_their_tables() {
        let aim9 = ProjectileSpec::read("missiles/aim-9x").unwrap();
        let first = &aim9.aero.drag[0];
        assert_eq!(aim9.drag_coefficient(first.mach - 1.0), first.cd, "held below the table");
        assert_eq!(aim9.drag_coefficient(10.0), aim9.aero.drag.last().unwrap().cd, "held above it");
        assert_eq!(aim9.max_g_at(aim9.aero.max_g_speed * 2.0), aim9.aero.max_g);
        assert!((aim9.max_g_at(aim9.aero.max_g_speed * 0.5) - aim9.aero.max_g * 0.25).abs() < 1e-3, "a quarter at half the speed");
    }
}
