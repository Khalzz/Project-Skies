/*
    Stores: everything that can hang on a hardpoint (see prefabs::loadout) - missiles, bombs, fuel tanks, pods.
    Each one describes itself in `assets/weapons/<category>/<name>/data.ron`: what it weighs and drags while
    carried, what it looks like, the tags a hardpoint can ask for and, for a weapon, how it flies (see prefabs::projectile::spec).
*/

pub mod carried;
pub mod dropped;
pub mod spec;
pub mod watch;

pub use carried::Carried;
pub use spec::{Shape, StoreCategory, StoreModel, StoreSpec};
