/*
    data.ron exactly as it's written - nothing checked, nothing resolved. load.rs turns it into a ProjectileSpec.
*/

use serde::Deserialize;

use crate::ext::game_object::Physics;
use crate::prefabs::stores::carried::Carried;

use super::{Aero, Fuze, Guidance, Motor, Warhead, ProjectileModel};

/// `data.ron` as written - plane-like: model, physics, then its systems.
#[derive(Deserialize)]
pub(super) struct ProjectileData {
    pub model: ProjectileModel,
    pub physics: Physics,
    #[serde(default)]
    pub motor: Motor,
    pub aero: Aero,
    #[serde(default)]
    pub guidance: Option<Guidance>,
    pub fuze: Fuze,
    pub warhead: Warhead,
    /// How long the trigger is held before it leaves the rail (s). 0 fires
    /// on the press.
    #[serde(default)]
    pub hold_to_launch: f32,
    #[serde(default)]
    pub carried: Carried, // how it hangs on the jet before it's fired - see stores::carried
}

// Parses `text` - optional fields are written plainly, like in the planes' data.ron
pub(super) fn parse(text: &str) -> Result<ProjectileData, ron::error::SpannedError> {
    let ron_options = ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME);
    ron_options.from_str(text)
}
