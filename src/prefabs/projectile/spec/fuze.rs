/*
    When it goes off: close enough to an aircraft once it's armed, or on its own once it's flown too long. The
    test itself is in prefabs::projectile::missile::fuze.
*/

use serde::Deserialize;

use super::positive;

/// `fuze: ( ... )` - when it goes off.
#[derive(Clone, Debug, Deserialize)]
pub struct Fuze {
    /// The collider proximity fuze: the blast sphere against each collider,
    /// plus a contact detonation. Off, a missile does not go off against
    /// aircraft. The test stays in place.
    #[serde(default)]
    pub collider_proximity: bool,
    /// It goes off passing this close to a collider (m).
    pub proximity_radius: f32,
    /// Seconds after launch before it can go off at all.
    #[serde(default)]
    pub arm_delay: f32,
    /// It self-destructs after this long (s).
    pub max_flight_time: f32,
}

impl Fuze {
    pub(super) fn check(&self) -> Result<(), String> {
        positive(self.proximity_radius, "fuze.proximity_radius")?;
        positive(self.max_flight_time, "fuze.max_flight_time")?;
        Ok(())
    }
}
