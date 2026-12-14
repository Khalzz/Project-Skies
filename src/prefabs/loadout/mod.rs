/*
    Loadout: the places on a unit where stores hang (hardpoints) and what hangs there - shared by anything that
    carries them: an aircraft's pylons, a SAM launcher's rails. It's a property on the unit's node, so anything
    can find a unit's stores without knowing what the unit is.

    The unit's definition says where its hardpoints are and what each one takes (`Hardpoint::accepting`); what
    goes on them is chosen when it's spawned (`LoadoutSetup`) and checked against that.
*/

pub mod hardpoint;
pub mod loadout;
pub mod mount;
pub mod setup;

pub use hardpoint::Hardpoint;
pub use loadout::{Loadout, Released};
pub use mount::Mount;
pub use setup::LoadoutSetup;
