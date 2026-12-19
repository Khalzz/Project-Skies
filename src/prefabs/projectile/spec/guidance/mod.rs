/*
    How it homes: how hard it steers at what it's found (proportional navigation), how far off its nose it can
    look, and - in `seeker` - what kind of seeker finds the target, with only that kind's own settings. The
    homing itself is flown in prefabs::projectile::missile::flight.

    In data.ron, the settings every guided weapon has, then its seeker:

        guidance: (
            navigation_constant: 4.0,
            guidance_delay: 0.3,
            gimbal_limit_deg: 90.0,
            seeker: InfraRed((
                lock_range: 18000.0,
                flare_resistance: 0.9,
            )),
        ),

    An unguided weapon has no `guidance` block at all.
*/

mod infrared;
mod radar;

pub use infrared::InfraRed;
pub use radar::{ActiveRadar, SemiActiveRadar};

use serde::Deserialize;

use super::positive;

/// How it finds its target.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub enum Seeker {
    /// Homes on heat (AIM-9).
    InfraRed(InfraRed),
    /// Its own radar (AIM-120).
    ActiveRadar(ActiveRadar),
    /// The launching aircraft's radar lights the target (AIM-7).
    SemiActiveRadar(SemiActiveRadar),
}

impl Seeker {
    // The furthest it can lock a target (m) - every kind has one
    pub fn lock_range(&self) -> f32 {
        match self {
            Seeker::InfraRed(seeker) => seeker.lock_range,
            Seeker::ActiveRadar(seeker) => seeker.lock_range,
            Seeker::SemiActiveRadar(seeker) => seeker.lock_range,
        }
    }

    // Its own settings checked, by the kind it is
    fn check(&self) -> Result<(), String> {
        match self {
            Seeker::InfraRed(seeker) => seeker.check(),
            Seeker::ActiveRadar(seeker) => seeker.check(),
            Seeker::SemiActiveRadar(seeker) => seeker.check(),
        }
    }
}

/// `guidance: ( ... )` - how it homes.
#[derive(Clone, Debug, Deserialize)]
pub struct Guidance {
    /// How far off its nose the seeker can look (deg) - past that it loses
    /// the target.
    #[serde(default = "ninety")]
    pub gimbal_limit_deg: f32,
    /// Proportional navigation's gain: how hard it turns per unit of the
    /// line of sight's turn rate - 3 to 5 for real missiles.
    #[serde(default = "four")]
    pub navigation_constant: f32,
    /// Seconds after launch before it starts guiding (clearing the
    /// aircraft).
    #[serde(default)]
    pub guidance_delay: f32,
    /// Launched at a target off past its seeker's view (a ground launcher pointing the other way), it swings
    /// round onto it for up to this long (s) instead of losing it - thrust-vectored, at `turnaround_rate_deg` -
    /// and homes normally once it's got it in front. Optional: 0, no turnaround.
    #[serde(default)]
    pub turnaround_time: f32,
    /// How fast it swings round in the turnaround (deg/s).
    #[serde(default)]
    pub turnaround_rate_deg: f32,
    pub seeker: Seeker,
}

impl Guidance {
    pub(in crate::prefabs::projectile::spec) fn check(&self) -> Result<(), String> {
        positive(self.navigation_constant, "guidance.navigation_constant")?;
        if !(0.0..=180.0).contains(&self.gimbal_limit_deg) {
            return Err("guidance.gimbal_limit_deg has to be 0 to 180".to_owned());
        }
        self.seeker.check()
    }

    // The furthest its seeker can lock a target (m)
    pub fn lock_range(&self) -> f32 {
        self.seeker.lock_range()
    }

    // Homes on heat - what the helmet's Fox-2 mode, the SCAN and the flares go by
    pub fn is_infrared(&self) -> bool {
        matches!(self.seeker, Seeker::InfraRed(_))
    }

    // Homes on a radar's return, its own or its launcher's - what a radar warning receiver hears
    pub fn is_radar(&self) -> bool {
        matches!(self.seeker, Seeker::ActiveRadar(_) | Seeker::SemiActiveRadar(_))
    }
}

fn ninety() -> f32 { 90.0 }
fn four() -> f32 { 4.0 }
