/*
    What it does when it goes off: a blast that takes HP off every surface it reaches and shoves the jet, both
    falling to nothing at its lethal radius. Shared with the bombs (see stores::spec).
*/

use serde::Deserialize;

use super::positive;

/// `warhead: ( ... )`.
#[derive(Clone, Debug, Deserialize)]
pub struct Warhead {
    pub mass: f32,
    /// How far the blast reaches (m). Damage falls from `damage` where it
    /// touches a surface to nothing at this distance. A pilot this close
    /// to the blast is killed.
    pub lethal_radius: f32,
    /// HP removed from a surface the blast touches. Less, in a straight
    /// line, the farther that surface is, out to `lethal_radius`.
    #[serde(default)]
    pub damage: f32,
    /// Newton-seconds of shove where the blast touches the jet, applied at
    /// that point so an off-center hit also spins it. Nothing at
    /// `lethal_radius`.
    #[serde(default)]
    pub impulse: f32,
}

impl Warhead {
    pub(super) fn check(&self) -> Result<(), String> {
        positive(self.lethal_radius, "warhead.lethal_radius")?;
        if self.damage < 0.0 {
            return Err(format!("warhead.damage can't be negative (it's {})", self.damage));
        }
        if self.impulse < 0.0 {
            return Err(format!("warhead.impulse can't be negative (it's {})", self.impulse));
        }
        Ok(())
    }
}
