/*
    Internal fuel: what's in the tanks, what the engines burn of it, and its weight. The jet's mass is its empty mass
    plus what's left (see Aircraft::fixed_update), so it gets lighter as it flies: quicker to climb and to turn, a
    lower stall speed. Run dry, the engines flame out and spool down to nothing.

    The burn follows the thrust each engine actually makes, not the lever, so it rises and falls with the spool:
    from idle to military power (the most dry thrust) it blends idle -> military, and through the afterburner
    military -> full afterburner. The rates are a single engine's.
*/

use crate::prefabs::aircraft::powerplant::engine::Engine;

pub struct Fuel {
    pub kg: f32,           // in the tanks now
    pub capacity_kg: f32,  // full
    pub idle_kg_s: f32,    // burn at idle thrust
    pub military_kg_s: f32, // at military power
    pub afterburner_kg_s: f32, // at full afterburner
    reported_kg: f32,      // the last whole kilogram the body's mass was set from
}

impl Fuel {
    // Tanks full
    pub fn new(capacity_kg: f32, idle_kg_s: f32, military_kg_s: f32, afterburner_kg_s: f32) -> Fuel {
        let capacity_kg = capacity_kg.max(0.0);
        Fuel {
            kg: capacity_kg,
            capacity_kg,
            idle_kg_s,
            military_kg_s,
            afterburner_kg_s,
            reported_kg: capacity_kg.round(),
        }
    }

    // No tanks at all: nothing burned, never runs dry
    pub fn none() -> Fuel {
        Fuel::new(0.0, 0.0, 0.0, 0.0)
    }

    pub fn has_tanks(&self) -> bool {
        self.capacity_kg > 0.0
    }

    pub fn is_empty(&self) -> bool {
        self.has_tanks() && self.kg <= 0.0
    }

    // What's in the tanks, clamped to them (refuel, a lighter loadout)
    pub fn set_kg(&mut self, kg: f32) {
        self.kg = kg.clamp(0.0, self.capacity_kg);
    }

    // kg/s `engine` burns at the thrust it makes right now
    pub fn burn_kg_s(&self, engine: &Engine) -> f32 {
        if engine.flamed_out || engine.failed || engine.max_thrust <= 0.0 {
            return 0.0;
        }
        let afterburner = engine.afterburner();
        if afterburner > 0.0 {
            return self.military_kg_s + (self.afterburner_kg_s - self.military_kg_s) * afterburner;
        }
        let idle = engine.thrust_map.idle();
        let military = engine.thrust_map.military();
        let thrust = engine.thrust / engine.max_thrust;
        let along = ((thrust - idle) / (military - idle).max(1e-6)).clamp(0.0, 1.0);
        self.idle_kg_s + (self.military_kg_s - self.idle_kg_s) * along
    }

    // One step of every engine burning; the engines flame out once it's gone, and light again if there's fuel
    pub fn burn(&mut self, engines: &mut [Engine], dt: f32) {
        if !self.has_tanks() {
            return;
        }
        let burned: f32 = engines.iter().map(|engine| self.burn_kg_s(engine)).sum::<f32>() * dt;
        self.kg = (self.kg - burned).max(0.0);
        let dry = self.is_empty();
        for engine in engines.iter_mut() {
            engine.flamed_out = dry;
        }
    }

    // The fuel left, when it's changed by a whole kilogram since the last time: the body's mass is set then, not
    // every step
    pub fn take_report(&mut self) -> Option<f32> {
        let rounded = self.kg.round();
        if rounded == self.reported_kg {
            return None;
        }
        self.reported_kg = rounded;
        Some(self.kg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefabs::aircraft::aircraft::Aircraft;
    use crate::prefabs::aircraft::powerplant::EngineRole;

    fn spooled(lever: f32) -> Aircraft {
        let mut jet = Aircraft::f16();
        jet.powerplant.set_lever(EngineRole::Main, lever);
        for _ in 0..2000 {
            jet.powerplant.spool(0.01);
        }
        jet
    }

    #[test]
    fn burn_follows_the_thrust() {
        let rate = |lever| {
            let jet = spooled(lever);
            jet.powerplant.fuel.burn_kg_s(&jet.powerplant.engines()[0])
        };
        let (idle, military, full) = (rate(0.0), rate(0.78), rate(1.0));
        assert!((idle - 0.18).abs() < 1e-3, "{idle}");
        assert!((military - 1.6).abs() < 1e-3, "{military}");
        assert!((full - 7.0).abs() < 1e-3, "{full}");
    }

    #[test]
    fn running_dry_flames_out_the_engine() {
        let mut jet = spooled(1.0);
        jet.powerplant.fuel.set_kg(1.0);
        for _ in 0..100 {
            jet.powerplant.spool(0.01);
        }
        assert!(jet.powerplant.fuel.is_empty());
        assert!(jet.powerplant.engines()[0].flamed_out);
        for _ in 0..1000 {
            jet.powerplant.spool(0.01);
        }
        assert_eq!(jet.powerplant.engines()[0].thrust, 0.0);
    }
}
