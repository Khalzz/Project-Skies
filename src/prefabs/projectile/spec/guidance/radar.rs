/*
    Radar seekers. For now they only carry their lock range: in flight they keep the target they were launched
    at and home on it (see prefabs::projectile::missile::flight) - what's special to each (an active one's own radar going
    on near the target, a semi-active one needing its launcher's lock, chaff) comes with their guidance.
*/

use serde::Deserialize;

use crate::prefabs::projectile::spec::positive;

// `seeker: ActiveRadar(( ... ))` - its own radar (AIM-120)
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct ActiveRadar {
    pub lock_range: f32, // m: the furthest it can lock a target
}

impl ActiveRadar {
    pub(super) fn check(&self) -> Result<(), String> {
        positive(self.lock_range, "guidance.seeker.lock_range")
    }
}

// `seeker: SemiActiveRadar(( ... ))` - homes on its launcher's radar lighting the target (AIM-7)
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct SemiActiveRadar {
    pub lock_range: f32, // m: the furthest it can lock a target
}

impl SemiActiveRadar {
    pub(super) fn check(&self) -> Result<(), String> {
        positive(self.lock_range, "guidance.seeker.lock_range")
    }
}
