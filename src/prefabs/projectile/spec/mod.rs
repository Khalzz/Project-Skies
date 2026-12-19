//! A weapon's definition - `assets/weapons/<category>/<name>/data.ron`, laid
//! out like a plane's (see plane::aircraft_spec): its `model`, its `physics`
//! body (rigidbody and colliders - the same `Physics` the planes use), then
//! its own systems - `motor`, `aero`, `guidance`, `fuze`, `warhead`. What its
//! flight will be simulated from: a point mass under thrust, drag and
//! gravity, turned by a guidance law within the G it can pull.
//!
//! `cargo test --bin project-skies projectile::spec` checks every weapon's
//! data.ron.

/*
    One file per block of data.ron, each with the struct it reads into and what it works out from it:
    - model:    what it looks like (model.rs)
    - motor:    the rocket motor - thrust and mass over the burn (motor.rs)
    - aero:     drag by Mach and the G it can pull (aero.rs)
    - guidance: how it homes, and the seeker it homes with (guidance/)
    - fuze:     when it goes off (fuze.rs)
    - warhead:  what it does when it does (warhead.rs)
    data.rs is the file as written, load.rs turns it into a checked ProjectileSpec.
*/

mod aero;
mod data;
mod fuze;
mod guidance;
mod load;
mod model;
mod motor;
mod warhead;

pub use aero::{Aero, DragPoint, SPEED_OF_SOUND};
pub use fuze::Fuze;
pub use guidance::{ActiveRadar, Guidance, InfraRed, Seeker, SemiActiveRadar};
pub use load::WEAPONS_DIR;
pub use model::ProjectileModel;
pub use motor::{Motor, MotorPhase};
pub use warhead::Warhead;

use serde::Deserialize;

use crate::ext::game_object::Physics;
use crate::prefabs::stores::carried::Carried;

/// What kind of weapon it is - from its category folder. Also what a
/// plane's pylon `accepts` (see plane::pylon_spec).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub enum ProjectileCategory {
    Missile,
    Bomb,
    Gun,
}

impl ProjectileCategory {
    pub fn from_folder(folder: &str) -> Option<Self> {
        match folder {
            "missiles" => Some(Self::Missile),
            "bombs" => Some(Self::Bomb),
            "guns" => Some(Self::Gun),
            _ => None,
        }
    }
}

// A loaded weapon: every block of its data.ron, checked, its model's path resolved (see load.rs)
#[derive(Clone, Debug)]
pub struct ProjectileSpec {
    /// Its folder under assets/weapons/ - what it's loaded by
    /// (`"missiles/aim-9x"`).
    pub id: String,
    pub category: ProjectileCategory,
    /// The model, its file resolved to its full path.
    pub model: ProjectileModel,
    /// The physics body - `physics.rigidbody.mass` is its launch mass.
    pub physics: Physics,
    pub motor: Motor,
    pub aero: Aero,
    pub guidance: Option<Guidance>, // None: unguided, it flies where it's launched
    pub fuze: Fuze,
    pub warhead: Warhead,
    /// How long the trigger is held before it leaves the rail (s). 0 fires
    /// on the press.
    pub hold_to_launch: f32,
    pub carried: Carried, // how it hangs on the jet before it's fired - what stores::spec makes its store from
}

impl ProjectileSpec {
    /// Whether its numbers make sense - masses and sizes positive, the
    /// propellant lighter than the whole, the drag table in Mach order...
    fn check(&self) -> Result<(), String> {
        let mass = self.physics.rigidbody.mass;
        positive(mass, "physics.rigidbody.mass")?;
        self.aero.check()?;
        self.motor.check(mass)?;
        if let Some(guidance) = &self.guidance {
            guidance.check()?;
        }
        self.fuze.check()?;
        self.warhead.check()?;
        if self.hold_to_launch < 0.0 {
            return Err(format!("hold_to_launch can't be negative (it's {})", self.hold_to_launch));
        }
        Ok(())
    }

    /// How long the motor burns, all phases (s).
    pub fn burn_time(&self) -> f32 {
        self.motor.burn_time()
    }

    /// The motor's thrust `time` seconds after launch (N) - 0 once it's
    /// burnt out.
    pub fn thrust_at(&self, time: f32) -> f32 {
        self.motor.thrust_at(time)
    }

    /// Its mass `time` seconds after launch (kg) - the propellant burnt off
    /// evenly over the burn.
    pub fn mass_at(&self, time: f32) -> f32 {
        self.physics.rigidbody.mass - self.motor.burnt_at(time)
    }

    /// The body tube's cross-section - what drag acts on (m²).
    pub fn reference_area(&self) -> f32 {
        self.aero.reference_area()
    }

    /// Its drag coefficient at `mach` - see `Aero::drag`.
    pub fn drag_coefficient(&self, mach: f32) -> f32 {
        self.aero.drag_coefficient(mach)
    }

    /// The most G it can pull at `speed` (m/s) - see `Aero::max_g_speed`.
    pub fn max_g_at(&self, speed: f32) -> f32 {
        self.aero.max_g_at(speed)
    }
}

// The check every block shares: `value` has to be above 0, `what` is its name in data.ron for the error
fn positive(value: f32, what: &str) -> Result<(), String> {
    if value > 0.0 { Ok(()) } else { Err(format!("{what} has to be more than 0 (it's {value})")) }
}
