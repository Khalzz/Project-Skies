/*
    The `carried: ( ... )` block every store's data.ron has - missiles, bombs, fuel tanks, pods: how it hangs on
    the jet before it's fired or dropped. What hardpoints can take it (`tags`, see loadout::Mount), the drag it
    adds while it's there (see Loadout) and how far under its hardpoint it sits (see Hardpoint). Once it's left
    the jet none of it matters.
*/

use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Carried {
    #[serde(default)]
    pub tags: Vec<String>,
    pub drag_area: Option<f32>, // m²: drag coefficient x area. Left out: a weapon's from its aero, else none
    pub hang: Option<f32>,      // m from the hardpoint down to its center line. Left out: its radius
}
