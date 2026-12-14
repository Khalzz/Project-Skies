/*
    G vision: what the G does to the pilot's eyes. Sustained positive G drains the blood from the head: the colors go,
    a black tunnel closes in from the edges and the view dims to black. Negative G pushes it in: a dark red tunnel and
    the whole view washing red. Held all the way, the pilot passes out (G-LOC) for a few seconds, fully black or red,
    then it clears from WAKE_UP_LEVEL.

    A crash's G is past anything a body takes: felt any way (`LETHAL_G`, all three axes together) it kills the
    pilot, and the vision goes black the way it does blacking out, only fast (`DYING_SECONDS`), for good.

    It isn't the instant G but how long it's been held past what the pilot takes, like flight games usually do it
    (DCS, IL-2): the farther past the tolerance, the faster it builds. Fed every frame by the camera from the jet's
    load factor, shown only through the pilot's eye (see Camera::screen_effects).
*/

use crate::screen_effects::ScreenEffects;

// Positive G taken indefinitely: a fighter pilot in an anti-G suit, straining. Past it, `blackout` builds up, the
// rate scaled by how far past: held at TOLERANCE + 4 (11 G) it takes ONSET seconds, 9 G 10 s, 13 G ~3.3 s
const POSITIVE_TOLERANCE_G: f32 = 7.0;
const POSITIVE_ONSET_SECONDS: f32 = 5.0;
const POSITIVE_RECOVERY_RATE: f32 = 0.3; // drained per second once under the tolerance

// Negative G taken indefinitely: far less, the suit doesn't help here. ONSET seconds held 1.5 G past it (-3 G)
const NEGATIVE_TOLERANCE_G: f32 = -1.5;
const NEGATIVE_ONSET_SECONDS: f32 = 3.0;
const NEGATIVE_RECOVERY_RATE: f32 = 0.4;

// G (any way) that kills: the accelerometers are smoothed over 60 ms, so it's a crash's impact, never a pull
const LETHAL_G: f32 = 40.0;
const DYING_SECONDS: f32 = 0.5; // from clear to black, killed

const UNCONSCIOUS_SECONDS: f32 = 5.0; // out this long once either reaches 1
const WAKE_UP_LEVEL: f32 = 0.75; // where both restart when coming to, clearing from there

pub struct GVision {
    pub blackout: f32, // 0 fine .. 1 blacked out (positive G)
    pub redout: f32,   // 0 fine .. 1 redded out (negative G)
    unconscious: f32,  // seconds left passed out, 0 awake
    dead: bool,        // killed by a crash's G
}

impl GVision {
    pub fn new() -> Self {
        Self { blackout: 0.0, redout: 0.0, unconscious: 0.0, dead: false }
    }

    // Passed out from G (G-LOC)
    pub fn is_unconscious(&self) -> bool {
        self.unconscious > 0.0
    }

    // Killed by G: the vision's going or gone, for good
    pub fn is_dead(&self) -> bool {
        self.dead
    }

    // Everything clear again, as on spawning in a new jet
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    // One frame at load factor `g` (positive: pushed into the seat), `felt` the G any way (its size)
    pub fn update(&mut self, g: f32, felt: f32, dt: f32) {
        if felt >= LETHAL_G {
            self.dead = true;
        }
        if self.dead {
            self.blackout = (self.blackout + dt / DYING_SECONDS).min(1.0);
            self.redout = 0.0;
            return;
        }
        if self.unconscious > 0.0 {
            self.unconscious -= dt;
            if self.unconscious <= 0.0 {
                self.unconscious = 0.0;
                self.blackout = self.blackout.min(WAKE_UP_LEVEL);
                self.redout = self.redout.min(WAKE_UP_LEVEL);
            }
            return;
        }

        if g > POSITIVE_TOLERANCE_G {
            self.blackout += (g - POSITIVE_TOLERANCE_G) / 4.0 / POSITIVE_ONSET_SECONDS * dt;
        } else {
            self.blackout -= POSITIVE_RECOVERY_RATE * dt;
        }
        if g < NEGATIVE_TOLERANCE_G {
            self.redout += (NEGATIVE_TOLERANCE_G - g) / 1.5 / NEGATIVE_ONSET_SECONDS * dt;
        } else {
            self.redout -= NEGATIVE_RECOVERY_RATE * dt;
        }
        self.blackout = self.blackout.clamp(0.0, 1.0);
        self.redout = self.redout.clamp(0.0, 1.0);

        if self.blackout >= 1.0 || self.redout >= 1.0 {
            self.unconscious = UNCONSCIOUS_SECONDS;
        }
    }

    /*
        As screen effects (the g_vision shader):
        - blacking out: the colors drain to black and white while a round tunnel closes in and the whole view dims,
          until everything is black
        - redding out: a dark red tunnel closing in, the whole view washing red
    */
    pub fn screen_effects(&self) -> ScreenEffects {
        let smoothstep = |edge0: f32, edge1: f32, x: f32| {
            let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };

        let mut effects = ScreenEffects::default();
        if self.redout > self.blackout {
            effects.tunnel = smoothstep(0.1, 1.0, self.redout);
            effects.tunnel_color = [0.12, 0.0, 0.0, 1.0];
            effects.tint = [0.35, 0.0, 0.0, smoothstep(0.25, 1.0, self.redout) * 0.6];
        } else {
            // All three start together; the colors are gone a bit before the end, the tunnel and the dimming
            // finish together on black
            const START: f32 = 0.05;
            effects.desaturation = smoothstep(START, 0.8, self.blackout);
            effects.tunnel = smoothstep(START, 1.0, self.blackout);
            effects.darkening = smoothstep(START, 1.0, self.blackout);
            effects.tunnel_color = [0.0, 0.0, 0.0, 1.0];
        }
        effects
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sustained_high_g_blacks_out_and_one_g_clears() {
        let mut vision = GVision::new();
        for _ in 0..(11.0 / 0.01) as usize {
            vision.update(9.0, 9.0, 0.01); // 9 G takes 10 s
        }
        assert!(vision.is_unconscious());
        assert!(vision.screen_effects().darkening > 0.99);
        for _ in 0..(UNCONSCIOUS_SECONDS / 0.01) as usize + 1000 {
            vision.update(1.0, 1.0, 0.01);
        }
        assert!(!vision.is_unconscious());
        assert_eq!(vision.screen_effects(), ScreenEffects::default());
    }

    #[test]
    fn a_crash_kills_and_goes_black() {
        let mut vision = GVision::new();
        vision.update(1.0, 80.0, 0.01);
        for _ in 0..(DYING_SECONDS / 0.01) as usize + 1 {
            vision.update(1.0, 1.0, 0.01);
        }
        assert!(vision.is_dead() && vision.screen_effects().darkening > 0.99);
    }

    #[test]
    fn negative_g_reds_out() {
        let mut vision = GVision::new();
        for _ in 0..200 {
            vision.update(-3.0, 3.0, 0.01);
        }
        let effects = vision.screen_effects();
        assert!(vision.redout > 0.5 && effects.tint[3] > 0.0 && effects.darkening == 0.0);
    }
}
