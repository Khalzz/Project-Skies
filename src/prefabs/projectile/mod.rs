/*
    Projectiles: everything that's launched and then flies on its own until it meets something - the jet only
    lets it go. What sets them apart is how they fly:
    - spec:    a launched store's definition, `assets/weapons/<category>/<name>/data.ron` - its motor, aero,
               guidance, fuze and warhead (what a missile is flown from)
    - missile: powered and guided, a node of its own each, flown from its spec
    - bomb:    unpowered, released off the rack and falling under gravity and drag
    - bullet:  gun rounds, too many for a node each - all of them on one node
*/

pub mod bomb;
pub mod bullet;
pub mod missile;
pub mod spec;
