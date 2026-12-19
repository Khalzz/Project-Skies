/*
    The rocket motor: thrust phases one after another from launch (boost, then sustain...), and the propellant
    they burn off evenly over the whole burn - so the weapon gets lighter until it burns out.
*/

use serde::Deserialize;

use super::positive;

/// One stretch of the motor's burn: `thrust` newtons for `duration` seconds.
#[derive(Clone, Debug, Deserialize)]
pub struct MotorPhase {
    pub duration: f32,
    pub thrust: f32,
}

/// `motor: ( ... )` - its rocket motor, the weapon's "engine". Optional: a
/// bomb has none.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Motor {
    /// One after another from launch - a boost, then a sustain...
    #[serde(default)]
    pub phases: Vec<MotorPhase>,
    /// What it burns (kg) - lost evenly over the burn.
    #[serde(default)]
    pub propellant_mass: f32,
}

impl Motor {
    // Its numbers against the weapon's whole launch `mass`: the propellant has to be part of it
    pub(super) fn check(&self, mass: f32) -> Result<(), String> {
        if self.propellant_mass < 0.0 || self.propellant_mass >= mass {
            return Err(format!("motor.propellant_mass ({}) has to be at least 0 and less than the mass ({mass})", self.propellant_mass));
        }
        for (index, phase) in self.phases.iter().enumerate() {
            positive(phase.duration, &format!("motor.phases[{index}].duration"))?;
            if phase.thrust < 0.0 {
                return Err(format!("motor.phases[{index}].thrust can't be negative"));
            }
        }
        if !self.phases.is_empty() && self.propellant_mass <= 0.0 {
            return Err("a motor with phases needs motor.propellant_mass".to_owned());
        }
        Ok(())
    }

    // How long it burns, all phases (s)
    pub fn burn_time(&self) -> f32 {
        self.phases.iter().map(|phase| phase.duration).sum()
    }

    // Its thrust `time` seconds after launch (N) - 0 once it's burnt out
    pub fn thrust_at(&self, time: f32) -> f32 {
        let mut start = 0.0;
        for phase in &self.phases {
            if time >= start && time < start + phase.duration {
                return phase.thrust;
            }
            start += phase.duration;
        }
        0.0
    }

    // The propellant burnt `time` seconds after launch (kg) - evenly over the burn
    pub fn burnt_at(&self, time: f32) -> f32 {
        let burn = self.burn_time();
        let burnt = if burn > 0.0 { (time / burn).clamp(0.0, 1.0) } else { 0.0 };
        self.propellant_mass * burnt
    }
}
