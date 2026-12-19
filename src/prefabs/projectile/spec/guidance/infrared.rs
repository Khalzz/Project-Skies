/*
    An infrared seeker: it homes on the brightest heat in its view (see prefabs::projectile::missile::heat) - so something
    hotter beside its target, the sun or a flare, can pull it off.
*/

use serde::Deserialize;

use crate::prefabs::projectile::spec::positive;

// `seeker: InfraRed(( ... ))`
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct InfraRed {
    pub lock_range: f32, // m: the furthest it can lock a target
    /// How well its seeker tells a flare from a jet (0..1) - the chance it
    /// ignores each flare that would otherwise pull it off: 0 falls for every
    /// one, 1 for none (see prefabs::projectile::missile::flight). Optional: 0.
    #[serde(default)]
    pub flare_resistance: f32,
}

impl InfraRed {
    pub(super) fn check(&self) -> Result<(), String> {
        positive(self.lock_range, "guidance.seeker.lock_range")?;
        if !(0.0..=1.0).contains(&self.flare_resistance) {
            return Err(format!("guidance.seeker.flare_resistance has to be 0 to 1 (it's {})", self.flare_resistance));
        }
        Ok(())
    }
}
